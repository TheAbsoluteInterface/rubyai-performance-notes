#![allow(deprecated)]
//! Ruby Notes — an Obsidian-class local Markdown vault, 100% Rust.
//!
//! Architecture modelled on zword (engine + CLI + MCP server + egui desktop
//! client): this library is the shared engine that all front ends drive.

pub mod app;
pub mod app_modals;
pub mod app_ui;
pub mod binary;
pub mod canvas;
pub mod cli;
pub mod canvas_view;
pub mod dither;
pub mod editor;
pub mod export;
pub mod graph;
pub mod graph_view;
pub mod markdown;
pub mod mcp;
pub mod reader;
pub mod templates;
pub mod theme;
pub mod util;
pub mod settings;
pub mod search;
pub mod vault;
pub mod widgets;
pub mod workspace;
