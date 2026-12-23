//! Files that the standalone app and several plugin instances may write at the same time.

use crate::lock_unpoisoned;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Replaces a file in one step: another process never reads it half written.
pub fn write_atomic(path: &Path, data: impl AsRef<[u8]>) -> io::Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let tmp = PathBuf::from(tmp);
    let done = fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, path));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// A JSON list, or an object of lists, that its editor saves whole. Saving applies what the editor
/// changed since it loaded, so entries added meanwhile by another window or process stay.
pub struct SharedLists {
    path: PathBuf,
    empty: Value,
    /// The lists as this editor last loaded or saved them
    base: Mutex<Value>,
}

impl SharedLists {
    /// `empty`: what a missing or broken file stands for (`[]`, or an object of empty lists).
    pub fn new(path: PathBuf, empty: Value) -> Self {
        Self { path, base: Mutex::new(empty.clone()), empty }
    }

    fn read(&self) -> Value {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|v| v.is_array() == self.empty.is_array() && v.is_object() == self.empty.is_object())
            .unwrap_or_else(|| self.empty.clone())
    }

    pub fn load(&self) -> Value {
        let v = self.read();
        *lock_unpoisoned(&self.base) = v.clone();
        v
    }

    pub fn save(&self, new: Value) -> Result<(), String> {
        let lists = |v: &Value| v.is_array() || v.as_object().is_some_and(|o| o.values().all(Value::is_array));
        if !lists(&new) || new.is_array() != self.empty.is_array() {
            return Err("Unexpected data: a list was expected".to_string());
        }
        let mut base = lock_unpoisoned(&self.base);
        let merged = merge(&base, &new, &self.read());
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("Failed to prepare data folder: {e}"))?;
        }
        let json = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())?;
        write_atomic(&self.path, json).map_err(|e| format!("Failed to save '{}': {e}", self.path.display()))?;
        *base = new;
        Ok(())
    }
}

/// `new`, plus what `disk` has that `base` had not and minus what it no longer has.
fn merge(base: &Value, new: &Value, disk: &Value) -> Value {
    match (new, disk) {
        (Value::Object(n), Value::Object(d)) => {
            let none = Value::Array(Vec::new());
            Value::Object(
                n.iter().map(|(k, v)| (k.clone(), merge(base.get(k).unwrap_or(&none), v, d.get(k).unwrap_or(&none)))).collect(),
            )
        }
        (Value::Array(n), Value::Array(d)) => {
            let set = |v: &[Value]| v.iter().map(Value::to_string).collect::<HashSet<_>>();
            let was = set(base.as_array().map_or(&[][..], |b| b));
            let (mine, on_disk) = (set(n), set(d));
            let kept = n.iter().filter(|v| {
                let k = v.to_string();
                on_disk.contains(&k) || !was.contains(&k)
            });
            let theirs = d.iter().filter(|v| {
                let k = v.to_string();
                !was.contains(&k) && !mine.contains(&k)
            });
            Value::Array(kept.chain(theirs).cloned().collect())
        }
        _ => new.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn two_editors_keep_each_others_entries() {
        let path = std::env::temp_dir().join("sycore_shared_lists_test.json");
        let _ = fs::remove_file(&path);
        let open = || SharedLists::new(path.clone(), json!({ "fx": [], "matrix": [] }));
        let (a, b) = (open(), open());
        a.load();
        a.save(json!({ "fx": ["1", "2"], "matrix": [] })).unwrap();
        assert_eq!(b.load()["fx"], json!(["1", "2"]));
        a.save(json!({ "fx": ["1", "2", "a"], "matrix": ["m"] })).unwrap();
        // b, which has not seen that, removes "1" and adds its own
        b.save(json!({ "fx": ["2", "b"], "matrix": [] })).unwrap();
        assert_eq!(a.load(), json!({ "fx": ["2", "b", "a"], "matrix": ["m"] }));
        // what the other removed does not come back
        b.save(json!({ "fx": ["2"], "matrix": [] })).unwrap();
        a.save(json!({ "fx": ["2", "b", "a", "c"], "matrix": ["m"] })).unwrap();
        assert_eq!(b.load()["fx"], json!(["2", "a", "c"]));
        assert!(b.save(json!("text")).is_err());
        let _ = fs::remove_file(&path);
    }
}
