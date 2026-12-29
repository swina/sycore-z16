//! SY.CORE Z-16 engine, shared by the standalone app (`src-tauri`) and the plugin.
//!
//! No audio device, MIDI port or UI here: the host creates an [`audio_engine::EngineCore`], sends it
//! [`audio_engine::AudioCommand`]s (or raw MIDI through [`midi_parser::MidiParser`]) and pulls audio
//! from an [`audio_engine::EngineRenderer`] on its own clock. A DAW plugin uses
//! [`host::HostInstance`], which puts these together.

pub mod analyzer;
pub mod audio_engine;
pub mod bank_manager;
pub mod commands;
pub mod commands_files;
pub mod drum_kit;
pub mod drum_library;
pub mod drum_machine;
mod drum_voices;
pub mod e4b_importer;
pub mod factory;
pub mod host;
pub mod keyboard_split;
pub mod manual;
pub mod master_tone;
pub mod mastering;
pub mod midi_file;
pub mod midi_parser;
pub mod modulation_matrix;
pub mod perf_controls;
pub mod perf_view;
pub mod performance;
pub mod performance_store;
pub mod rack_control;
pub mod seq_library;
pub mod sequencer;
pub mod session;
pub mod sf2_importer;
pub mod shared_file;
pub mod takes;
pub mod two_sides;
pub mod voice_engine;
pub mod zip_reader;
pub mod zip_writer;
pub mod zplane_filter;

use std::sync::{Mutex, MutexGuard};

/// Locks `m` even if a thread panicked while holding it.
pub fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
