//! Desktop UI (eframe/egui). All math lives in the library; this module only
//! edits inputs, caches results and draws them.

mod charts;
mod inputs;
mod views;

use eframe::egui;
use loan_payment_calc::engine::{AffordabilityInput, Issue, LoanInput, LoanResult, calculate};
use loan_payment_calc::{export, share};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

pub type Outcome = Result<LoanResult, Vec<Issue>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    pub input: LoanInput,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    #[default]
    Summary,
    Schedule,
    Compare,
    Affordability,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grouping {
    #[default]
    Payment,
    Year,
}

/// Everything that is persisted between launches.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub scenarios: Vec<Scenario>,
    pub selected: usize,
    pub view: View,
    pub affordability: AffordabilityInput,
    pub grouping: Grouping,
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            scenarios: vec![Scenario { name: "Scenario 1".into(), input: LoanInput::default() }],
            selected: 0,
            view: View::Summary,
            affordability: AffordabilityInput::default(),
            grouping: Grouping::Payment,
        }
    }
}

impl AppState {
    pub fn current(&self) -> &Scenario {
        &self.scenarios[self.selected]
    }

    pub fn current_mut(&mut self) -> &mut Scenario {
        &mut self.scenarios[self.selected]
    }

    pub fn add_scenario(&mut self, name: Option<String>, input: LoanInput) {
        let name = name.unwrap_or_else(|| self.unique_name("Scenario"));
        self.scenarios.push(Scenario { name, input });
        self.selected = self.scenarios.len() - 1;
    }

    pub fn duplicate_current(&mut self) {
        let src = self.current().clone();
        let name = self.unique_name(&format!("{} (copy)", src.name));
        self.add_scenario(Some(name), src.input);
    }

    pub fn delete_current(&mut self) {
        if self.scenarios.len() > 1 {
            self.scenarios.remove(self.selected);
            self.selected = self.selected.min(self.scenarios.len() - 1);
        }
    }

    fn unique_name(&self, base: &str) -> String {
        (1..)
            .map(|i| if base == "Scenario" || i > 1 { format!("{base} {i}") } else { base.to_string() })
            .find(|n| self.scenarios.iter().all(|s| &s.name != n))
            .expect("infinite iterator")
    }
}

pub enum Status {
    Info(String),
    Error(String),
}

pub struct LoanApp {
    pub state: AppState,
    /// Results keyed by the exact input that produced them; recomputed only on change.
    cache: Vec<Option<(LoanInput, Rc<Outcome>)>>,
    /// Text of the "load share string" window while it is open.
    share_input: Option<String>,
    status: Option<Status>,
}

impl LoanApp {
    pub fn new(cc: &eframe::CreationContext<'_>, preload: Option<String>) -> Self {
        let mut state: AppState =
            cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        if state.scenarios.is_empty() {
            state = AppState::default();
        }
        state.selected = state.selected.min(state.scenarios.len() - 1);

        let mut app = LoanApp { state, cache: Vec::new(), share_input: None, status: None };
        if let Some(q) = preload {
            app.load_share_string(&q);
        }
        app
    }

    /// The (cached) calculation result for scenario `i`.
    pub fn outcome(&mut self, i: usize) -> Rc<Outcome> {
        self.cache.resize(self.state.scenarios.len(), None);
        let input = &self.state.scenarios[i].input;
        match &self.cache[i] {
            Some((cached, out)) if cached == input => out.clone(),
            _ => {
                let out = Rc::new(calculate(input));
                self.cache[i] = Some((input.clone(), out.clone()));
                out
            }
        }
    }

    fn load_share_string(&mut self, text: &str) -> bool {
        match share::from_query(text) {
            Ok(input) => {
                self.state.add_scenario(None, input);
                self.status = Some(Status::Info("Loaded scenario from share string.".into()));
                true
            }
            Err(e) => {
                self.status = Some(Status::Error(format!("Could not read share string: {e}")));
                false
            }
        }
    }

    fn copy_share_string(&mut self, ctx: &egui::Context) {
        let q = share::to_query(&self.state.current().input);
        ctx.copy_text(q.clone());
        self.status = Some(Status::Info(format!("Copied: {q}")));
    }

    fn export_csv(&mut self, annual: bool) {
        let outcome = self.outcome(self.state.selected);
        let Ok(res) = outcome.as_ref() else {
            self.status = Some(Status::Error("Fix the input errors before exporting.".into()));
            return;
        };
        let (csv, suffix) = if annual {
            (export::annual_to_csv(&loan_payment_calc::engine::annual_summary(&res.schedule)), "annual")
        } else {
            (export::schedule_to_csv(&res.schedule), "schedule")
        };
        let file_name = format!("{}-{suffix}.csv", sanitize(&self.state.current().name));
        let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(file_name).save_file()
        else {
            return;
        };
        self.status = Some(match std::fs::write(&path, csv) {
            Ok(()) => Status::Info(format!("Saved {}", path.display())),
            Err(e) => Status::Error(format!("Could not save {}: {e}", path.display())),
        });
    }

    fn save_scenarios(&mut self) {
        let Some(path) =
            rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("loan-scenarios.json").save_file()
        else {
            return;
        };
        let result = serde_json::to_string_pretty(&self.state.scenarios)
            .map_err(|e| e.to_string())
            .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()));
        self.status = Some(match result {
            Ok(()) => Status::Info(format!("Saved {} scenario(s) to {}", self.state.scenarios.len(), path.display())),
            Err(e) => Status::Error(format!("Could not save: {e}")),
        });
    }

    fn open_scenarios(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() else {
            return;
        };
        let result = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str::<Vec<Scenario>>(&s).map_err(|e| e.to_string()));
        self.status = Some(match result {
            Ok(list) if !list.is_empty() => {
                let n = list.len();
                for s in list {
                    self.state.add_scenario(Some(s.name), s.input);
                }
                Status::Info(format!("Added {n} scenario(s) from {}", path.display()))
            }
            Ok(_) => Status::Error("That file contains no scenarios.".into()),
            Err(e) => Status::Error(format!("Could not open {}: {e}", path.display())),
        });
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Export schedule (CSV)…").clicked() {
                    ui.close();
                    self.export_csv(false);
                }
                if ui.button("Export yearly summary (CSV)…").clicked() {
                    ui.close();
                    self.export_csv(true);
                }
                ui.separator();
                if ui.button("Open scenarios…").clicked() {
                    ui.close();
                    self.open_scenarios();
                }
                if ui.button("Save all scenarios…").clicked() {
                    ui.close();
                    self.save_scenarios();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Scenario", |ui| {
                if ui.button("New").clicked() {
                    self.state.add_scenario(None, LoanInput::default());
                    ui.close();
                }
                if ui.button("Duplicate").clicked() {
                    self.state.duplicate_current();
                    ui.close();
                }
                if ui.add_enabled(self.state.scenarios.len() > 1, egui::Button::new("Delete")).clicked() {
                    self.state.delete_current();
                    ui.close();
                }
                ui.separator();
                if ui.button("Copy share string").clicked() {
                    self.copy_share_string(ui.ctx());
                    ui.close();
                }
                if ui.button("Load from share string…").clicked() {
                    self.share_input = Some(String::new());
                    ui.close();
                }
            });
            ui.separator();
            let view = &mut self.state.view;
            ui.selectable_value(view, View::Summary, "📊 Summary");
            ui.selectable_value(view, View::Schedule, "📅 Schedule");
            ui.selectable_value(view, View::Compare, "⚖ Compare");
            ui.selectable_value(view, View::Affordability, "🏠 How much can I borrow?");
        });
    }

    fn share_window(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.share_input.take() else { return };
        let mut open = true;
        let mut done = false;
        egui::Window::new("Load scenario from share string")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Paste a share string, e.g. amount=300000&rate=6.5&term=30");
                let edit = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Load").clicked() || enter) && self.load_share_string(&text) {
                    done = true;
                }
            });
        if open && !done {
            self.share_input = Some(text);
        }
    }
}

fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if s.is_empty() { "loan".into() } else { s }
}

impl eframe::App for LoanApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));

        egui::Panel::bottom("status").show(ui, |ui| match &self.status {
            Some(Status::Info(m)) => {
                ui.label(m);
            }
            Some(Status::Error(m)) => {
                ui.colored_label(ui.visuals().error_fg_color, m);
            }
            None => {
                ui.weak("Tip: every input updates the results instantly. Use Scenario → Copy share string to bookmark a scenario.");
            }
        });

        egui::Panel::left("inputs").resizable(true).default_size(380.0).min_size(320.0).show(ui, |ui| {
            inputs::show(ui, &mut self.state);
        });

        egui::CentralPanel::default().show(ui, |ui| match self.state.view {
            View::Summary => {
                let out = self.outcome(self.state.selected);
                views::summary(ui, &mut self.state, &out);
            }
            View::Schedule => {
                let out = self.outcome(self.state.selected);
                if let Some(annual) = views::schedule(ui, &mut self.state, &out) {
                    self.export_csv(annual);
                }
            }
            View::Compare => {
                let outcomes: Vec<Rc<Outcome>> = (0..self.state.scenarios.len()).map(|i| self.outcome(i)).collect();
                views::compare(ui, &mut self.state, &outcomes);
            }
            View::Affordability => views::affordability(ui, &mut self.state),
        });

        self.share_window(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.state);
    }
}
