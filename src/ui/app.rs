use crate::{
    core::traits::{Game, GameStatus, Position, SearchInfo, SearchLimits},
    engine::executor::{ExecutorEvent, SearchExecutor},
    game::gomoku::{
        bitboard::GomokuPosition,
        game::GomokuGame,
        types::{BOARD_SIZE, GomokuMove, Player},
    },
};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, Stroke, Vec2};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
    time::Duration,
};

#[derive(PartialEq, Eq)]
pub enum InputMode {
    Normal,
    AiThinking,
    GameOver,
}

#[derive(Clone, Copy, PartialEq)]
pub struct GameSettings {
    pub human_color: Player,
    pub ai_time_limit: u64,
    pub ai_depth: u8,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            human_color: Player::Black,
            ai_time_limit: 3,
            ai_depth: 16,
        }
    }
}

pub struct App {
    pub game: GomokuGame,
    pub mode: InputMode,
    pub settings: GameSettings,
    pub last_search_info: Option<SearchInfo<GomokuMove>>,
    pub status_message: String,
    pub executor: Arc<SearchExecutor>,
    pub rx_event: Receiver<ExecutorEvent>,
    pub last_move_highlight: Option<GomokuMove>,
}

impl App {
    pub fn new(executor: Arc<SearchExecutor>, rx_event: Receiver<ExecutorEvent>) -> Self {
        Self {
            game: GomokuGame::new(),
            mode: InputMode::Normal,
            settings: GameSettings::default(),
            last_search_info: None,
            status_message: "Ready. You play Black. Click to place stone.".to_string(),
            executor,
            rx_event,
            last_move_highlight: None,
        }
    }

    fn handle_engine_events(&mut self) {
        while let Ok(event) = self.rx_event.try_recv() {
            match event {
                ExecutorEvent::SearchInfo(info) => {
                    self.last_search_info = Some(info);
                }
                ExecutorEvent::BestMove(m) => {
                    self.make_move(m);
                    self.mode = InputMode::Normal;
                    self.status_message = format!("AI moved: {:?}. Your turn.", m);
                    self.check_game_over();
                }
            }
        }
    }

    fn make_move(&mut self, m: GomokuMove) {
        if self.game.play(m) {
            self.last_move_highlight = Some(m);
        }
    }

    fn handle_undo(&mut self) {
        if self.mode == InputMode::AiThinking {
            return;
        }

        self.game.undo_until_player(self.settings.human_color);

        self.last_move_highlight = self.game.history().last().cloned();
        self.mode = InputMode::Normal;
        self.status_message = "Undo successful. Your turn.".to_string();
    }

    fn check_game_over(&mut self) {
        match self.game.position().game_status() {
            GameStatus::Won(p) => {
                self.mode = InputMode::GameOver;
                self.status_message = format!("Game Over! Winner: {:?}", p);
            }
            GameStatus::Draw => {
                self.mode = InputMode::GameOver;
                self.status_message = "Game Over! Draw.".to_string();
            }
            GameStatus::Ongoing => {}
        }
    }

    fn trigger_ai(&mut self) {
        self.mode = InputMode::AiThinking;
        self.status_message = "AI is thinking...".to_string();
        self.last_search_info = None;

        let limits = SearchLimits {
            max_time: Some(Duration::from_secs(self.settings.ai_time_limit)),
            max_depth: Some(self.settings.ai_depth),
            max_nodes: None,
        };

        self.executor.start(self.game.position().clone(), limits);
    }

    fn reset_game(&mut self) {
        self.game.reset();
        self.mode = InputMode::Normal;
        self.last_search_info = None;
        self.last_move_highlight = None;

        self.executor.stop();

        match self.settings.human_color {
            Player::Black => {
                self.status_message = "New Game. You play Black.".to_string();
            }
            Player::White => {
                self.status_message = "New Game. AI plays Black (Thinking...).".to_string();
                self.trigger_ai();
            }
        }
    }

    fn render_side_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("info_panel")
            .min_width(250.0)
            .show(ctx, |ui| {
                ui.heading("Gomoku AI");
                ui.separator();
                ui.label(format!("Status: {}", self.status_message));
                ui.add_space(10.0);

                ui.group(|ui| {
                    ui.heading("Game Settings");
                    ui.horizontal(|ui| {
                        ui.label("You play:");
                        ui.radio_value(&mut self.settings.human_color, Player::Black, "Black");
                        ui.radio_value(&mut self.settings.human_color, Player::White, "White");
                    });
                    ui.add(
                        egui::Slider::new(&mut self.settings.ai_time_limit, 1..=10)
                            .text("AI Time (s)"),
                    );
                    ui.add(egui::Slider::new(&mut self.settings.ai_depth, 8..=32).text("AI Depth"));

                    ui.add_space(5.0);
                    if ui.button("Start New Game").clicked() {
                        self.reset_game();
                    }

                    ui.add_space(5.0);
                    let can_undo =
                        !self.game.history().is_empty() && self.mode != InputMode::AiThinking;
                    if ui
                        .add_enabled(can_undo, egui::Button::new("Undo Last Move"))
                        .clicked()
                    {
                        self.handle_undo();
                    }
                });

                ui.separator();
                ui.heading("Engine Stats");
                if let Some(info) = &self.last_search_info {
                    ui.label(format!("Depth: {}/{}", info.depth, info.sel_depth));
                    ui.label(format!("Score: {}", info.score));
                    ui.label(format!("Nodes: {:.2} M", info.nodes as f64 / 1_000_000.0));
                    ui.label(format!("NPS: {:.2} k", info.nps as f64 / 1000.0));
                    ui.label(format!("Hash: {:.1}%", info.hashfull as f64 / 10.0));
                    ui.label(format!("Time: {:.2}s", info.time_elapsed.as_secs_f32()));
                    if let Some(pv) = info.best_line.first() {
                        ui.label(format!("Best Move: {:?}", pv));
                    }
                } else {
                    ui.label("Waiting for AI...");
                }
            });
    }

    fn render_board_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let available_size = ui.available_size();
            let min_dim = available_size.x.min(available_size.y);
            let board_size_px = min_dim - 40.0;

            ui.vertical_centered(|ui| {
                ui.add_space(20.0);

                let (response, painter) =
                    ui.allocate_painter(Vec2::splat(board_size_px), Sense::click());
                let rect = response.rect;

                self.paint_board(&painter, rect);

                let is_my_turn = self.game.position().current_player() == self.settings.human_color;
                if self.mode == InputMode::Normal && is_my_turn && response.clicked() {
                    if let Some(pointer_pos) = response.interact_pointer_pos() {
                        self.handle_board_interaction(pointer_pos, rect);
                    }
                }
            });
        });
    }

    fn paint_board(&self, painter: &Painter, rect: Rect) {
        let size = rect.width();
        let start_pos = rect.min;
        let cell_size = size / (BOARD_SIZE as f32);
        let half_cell = cell_size / 2.0;
        let grid_color = Color32::from_rgb(50, 50, 50);
        let stroke = Stroke::new(1.0, grid_color);

        for i in 0..BOARD_SIZE {
            let pos = i as f32 * cell_size + half_cell;
            painter.line_segment(
                [
                    start_pos + Vec2::new(pos, half_cell),
                    start_pos + Vec2::new(pos, size - half_cell),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    start_pos + Vec2::new(half_cell, pos),
                    start_pos + Vec2::new(size - half_cell, pos),
                ],
                stroke,
            );
        }

        let star_points = [(3, 3), (3, 11), (7, 7), (11, 3), (11, 11)];
        for &(r, c) in &star_points {
            let center = start_pos
                + Vec2::new(
                    c as f32 * cell_size + half_cell,
                    r as f32 * cell_size + half_cell,
                );
            painter.circle_filled(center, 3.0, grid_color);
        }

        let pos = self.game.position();
        for r in 0..BOARD_SIZE {
            for c in 0..BOARD_SIZE {
                let m = GomokuMove::new(r as u8, c as u8);
                let idx = m.index;
                let center = start_pos
                    + Vec2::new(
                        c as f32 * cell_size + half_cell,
                        r as f32 * cell_size + half_cell,
                    );

                if pos.black.has(idx) {
                    self.paint_stone(
                        painter,
                        center,
                        half_cell,
                        Color32::BLACK,
                        Color32::DARK_GRAY,
                    );
                } else if pos.white.has(idx) {
                    self.paint_stone(painter, center, half_cell, Color32::WHITE, Color32::GRAY);
                }
            }
        }

        if let Some(last) = self.last_move_highlight {
            let (r, c) = last.to_coords();
            let center = start_pos
                + Vec2::new(
                    c as f32 * cell_size + half_cell,
                    r as f32 * cell_size + half_cell,
                );
            painter.circle_filled(center, 4.0, Color32::RED);
        }
    }

    fn paint_stone(
        &self,
        painter: &Painter,
        center: Pos2,
        radius: f32,
        fill: Color32,
        stroke: Color32,
    ) {
        painter.circle_filled(center, radius * 0.85, fill);
        painter.circle_stroke(center, radius * 0.85, Stroke::new(1.0, stroke));
    }

    fn handle_board_interaction(&mut self, pointer_pos: Pos2, rect: Rect) {
        let size = rect.width();
        let start_pos = rect.min;
        let cell_size = size / (BOARD_SIZE as f32);
        let relative = pointer_pos - start_pos;
        let col = (relative.x / cell_size).floor() as i32;
        let row = (relative.y / cell_size).floor() as i32;

        if col >= 0 && col < BOARD_SIZE as i32 && row >= 0 && row < BOARD_SIZE as i32 {
            let m = GomokuMove::new(row as u8, col as u8);
            let idx = m.index;
            let pos = self.game.position();

            if !pos.black.has(idx) && !pos.white.has(idx) {
                self.make_move(m);
                self.check_game_over();
                if self.mode != InputMode::GameOver {
                    self.trigger_ai();
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_engine_events();

        if self.mode == InputMode::AiThinking {
            ctx.request_repaint();
        }

        self.render_side_panel(ctx);
        self.render_board_panel(ctx);
    }
}
