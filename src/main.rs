#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod core;
mod engine;
mod game;
mod ui;

use crate::{
    engine::executor::{ExecutorEvent, SearchExecutor},
    ui::app::App,
};
use eframe::{NativeOptions, egui::ViewportBuilder};
use std::sync::{Arc, mpsc};

fn main() -> eframe::Result<()> {
    let (tx_event, rx_event) = mpsc::channel::<ExecutorEvent>();

    let executor = Arc::new(SearchExecutor::new(tx_event));

    let options = NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([900.0, 650.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Rust Gomoku AI",
        options,
        Box::new(move |_cc| Ok(Box::new(App::new(executor, rx_event)))),
    )
}
