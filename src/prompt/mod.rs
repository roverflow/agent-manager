//! The Global prompt screen: authoring shared instructions, reusable blocks, per-agent
//! additions, drift review, and snapshot history.

pub(crate) mod diff;
mod history;
mod inspector;
mod panel;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use am_core::agents::AgentKey;
use am_core::prompts::{
    Addition, Block, Digest, Mode, Outcome as PromptOutcome, Part, Prompt, Snapshot, Status,
    SyncRequest, Take, Undo as PromptUndo, estimate_tokens, render,
};
use am_core::{Error, PromptAgent, PromptOverview};
use rune::TextEdit;

use crate::outcome::{Outcome, UndoKind};
use crate::state::State;
use crate::status::several;

pub(crate) use view::{format_size, mono_editor_style, view};

/// 2% of a 200K context window; longer global prompts dilute instruction following.
pub(crate) const TOKEN_BUDGET: usize = 4_000;

/// What has been loaded from disk for the Global prompt screen.
#[derive(Default)]
pub(crate) enum PromptLoad {
    #[default]
    Loading,
    Ready(Box<PromptOverview>),
    Failed(String),
}

/// Whether the base editor shows raw text or the combined rendered prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum EditorMode {
    #[default]
    Write,
    Preview,
}

/// Which tab is active inside an agent's inspector.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AgentTab {
    #[default]
    Changes,
    Preview,
    Custom,
    History,
}

/// Text fields for one reusable block.
#[derive(Default)]
pub(crate) struct BlockEdit {
    pub(crate) name: TextEdit,
    pub(crate) content: TextEdit,
}

/// Loaded snapshots for one file path.
#[derive(Clone)]
pub(crate) enum SnapshotsLoad {
    Loading,
    Ready(Vec<Snapshot>),
    Failed(String),
}

/// Loaded content of one snapshot blob.
#[derive(Clone)]
pub(crate) enum SnapshotText {
    Loading,
    Ready(String),
    Failed(String),
}

/// What the Global prompt screen holds across frames and page switches.
#[derive(Default)]
pub(crate) struct PromptScreen {
    pub(crate) load: PromptLoad,
    /// The live prompt being edited.
    pub(crate) draft: Prompt,
    /// The last prompt known to be on disk.
    pub(crate) saved: Prompt,
    pub(crate) base_edit: TextEdit,
    pub(crate) block_edits: BTreeMap<String, BlockEdit>,
    pub(crate) addition_edits: BTreeMap<AgentKey, TextEdit>,
    pub(crate) editor_mode: EditorMode,
    /// Which block is expanded for editing.
    pub(crate) open_block: Option<String>,
    /// Which agent is open in the right inspector.
    pub(crate) open_agent: Option<AgentKey>,
    pub(crate) agent_tab: AgentTab,
    /// Whether the "Other agents" disclosure is open.
    pub(crate) show_others: bool,
    pub(crate) saving: bool,
    pub(crate) syncing: bool,
    pub(crate) snapshots: BTreeMap<PathBuf, SnapshotsLoad>,
    pub(crate) snapshot_texts: BTreeMap<String, SnapshotText>,
    /// Which snapshot index is expanded to show its diff.
    pub(crate) open_snapshot: Option<usize>,
    /// The last block removed, so Undo puts it back at its position.
    deleted_block: Option<(usize, Block)>,
    /// Monotonic token and payload for the last undoable prompt disk operation.
    undo_seq: u64,
    last_undo: Option<(u64, PromptUndo)>,
    /// Monotonic id for new user-created blocks.
    next_block: u64,
}

impl PromptScreen {
    pub(crate) fn overview(&self) -> Option<&PromptOverview> {
        match &self.load {
            PromptLoad::Ready(overview) => Some(overview),
            PromptLoad::Loading | PromptLoad::Failed(_) => None,
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// Closes the open agent inspector, or else collapses an open block.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.open_agent.take().is_some() {
            self.open_snapshot = None;
            return true;
        }
        self.open_block.take().is_some()
    }

    /// Populates screen state from a loaded [`PromptOverview`].
    ///
    /// When `replace_draft` is false and the user has unsaved edits, the draft is kept while
    /// agent file statuses refresh underneath.
    pub(crate) fn apply_loaded(&mut self, overview: PromptOverview, replace_draft: bool) {
        let on_disk = (*overview.prompt).clone();
        let should_sync_draft =
            replace_draft || matches!(self.load, PromptLoad::Loading) || !self.dirty();
        self.saved = on_disk.clone();
        if should_sync_draft {
            self.set_draft(on_disk);
        }
        if let Some(open) = &self.open_agent
            && !overview
                .agents
                .iter()
                .any(|agent| agent.key == *open && agent.file.is_ok())
        {
            self.open_agent = None;
            self.open_snapshot = None;
        }
        self.load = PromptLoad::Ready(Box::new(overview));
    }

    pub(crate) fn set_draft(&mut self, prompt: Prompt) {
        if self.base_edit.text != prompt.base {
            self.base_edit = TextEdit::new(&prompt.base);
        }
        let ids: Vec<String> = prompt.blocks.iter().map(|b| b.id.clone()).collect();
        self.block_edits.retain(|id, _| ids.contains(id));
        for block in &prompt.blocks {
            let entry = self.block_edits.entry(block.id.clone()).or_default();
            if entry.name.text != block.name {
                entry.name = TextEdit::new(&block.name);
            }
            if entry.content.text != block.content {
                entry.content = TextEdit::new(&block.content);
            }
        }
        self.addition_edits
            .retain(|key, _| prompt.additions.contains_key(key));
        for (key, addition) in &prompt.additions {
            let entry = self.addition_edits.entry(key.clone()).or_default();
            if entry.text != addition.text {
                *entry = TextEdit::new(&addition.text);
            }
        }
        self.draft = prompt;
    }

    pub(crate) fn sync_base_from_edit(&mut self) {
        self.draft.base = self.base_edit.text.clone();
    }

    pub(crate) fn sync_block_from_edit(&mut self, id: &str) {
        let Some(edit) = self.block_edits.get(id) else {
            return;
        };
        if let Some(block) = self.draft.blocks.iter_mut().find(|b| b.id == id) {
            block.name = edit.name.text.clone();
            block.content = edit.content.text.clone();
        }
    }

    pub(crate) fn sync_addition_from_edit(&mut self, key: &AgentKey) {
        let Some(edit) = self.addition_edits.get(key) else {
            return;
        };
        let text = edit.text.clone();
        let entry = self.draft.additions.entry(key.clone()).or_default();
        entry.text = text;
        if entry.mode == Mode::Append && entry.text.is_empty() {
            self.draft.additions.remove(key);
        }
    }

    pub(crate) fn set_addition_mode(&mut self, key: &AgentKey, mode: Mode) {
        let entry = self.draft.additions.entry(key.clone()).or_default();
        entry.mode = mode;
        if entry.mode == Mode::Append && entry.text.is_empty() {
            self.draft.additions.remove(key);
        }
    }

    pub(crate) fn addition_for(&self, key: &AgentKey) -> Addition {
        self.draft.additions.get(key).cloned().unwrap_or_default()
    }

    pub(crate) fn ensure_addition_edit(&mut self, key: &AgentKey) {
        if !self.addition_edits.contains_key(key) {
            let text = self
                .draft
                .additions
                .get(key)
                .map_or("", |one| one.text.as_str());
            self.addition_edits.insert(key.clone(), TextEdit::new(text));
        }
    }

    fn record_undo(&mut self, undo: PromptUndo) -> UndoKind {
        self.undo_seq += 1;
        let token = self.undo_seq;
        self.last_undo = Some((token, undo));
        UndoKind::Prompt(token)
    }

    fn new_block_id(&mut self) -> String {
        loop {
            self.next_block += 1;
            let id = format!("block-{}", self.next_block);
            if !self.draft.blocks.iter().any(|block| block.id == id) {
                return id;
            }
        }
    }
}

impl State {
    /// Opens the Global prompt screen and loads fresh state from disk.
    pub(crate) fn open_prompt(&mut self) {
        self.page = crate::state::Page::Prompt;
        self.load_prompt(false);
    }

    /// Reads the global prompt and every agent's instruction file from disk.
    pub(crate) fn load_prompt(&mut self, replace_draft: bool) {
        if !self.is_connected() {
            return;
        }
        let job = |app: &am_core::App| app.prompt_overview().map_err(|error| error.to_string());
        if let Err(error) = self.work(job, move |state, result, _| match result {
            Ok(overview) => {
                let open_path = state.open_agent_snapshot_path(&overview);
                state.prompt.apply_loaded(overview, replace_draft);
                if let Some(path) = open_path {
                    state.load_prompt_snapshots(path);
                }
            }
            Err(error) => state.prompt.load = PromptLoad::Failed(error),
        }) {
            self.prompt.load = PromptLoad::Failed(error.to_string());
        }
    }

    fn open_agent_snapshot_path(&self, overview: &PromptOverview) -> Option<PathBuf> {
        if self.prompt.agent_tab != AgentTab::History {
            return None;
        }
        let key = self.prompt.open_agent.as_ref()?;
        overview
            .agents
            .iter()
            .find(|agent| agent.key == *key)
            .and_then(|agent| agent.file.as_ref().ok())
            .map(|file| file.path.clone())
    }

    /// Saves any unsaved prompt edits to `prompts.json` without touching agent files.
    pub(crate) fn save_prompt(&mut self) {
        if !self.prompt.dirty() || self.prompt.saving {
            return;
        }
        let to_save = self.prompt.draft.clone();
        if !self.is_connected() {
            self.prompt.saved = to_save;
            return;
        }
        self.prompt.saving = true;
        let expected = to_save.clone();
        let job = move |app: &am_core::App| {
            app.save_prompt(to_save)?;
            app.prompt_overview()
        };
        if let Err(error) = self.work(job, move |state, result, _| {
            state.prompt.saving = false;
            match result {
                Ok(overview) => {
                    state.prompt.saved = expected;
                    state.prompt.apply_loaded(overview, false);
                }
                Err(error) => state.outcome = Some(Outcome::failed(&error)),
            }
        }) {
            self.prompt.saving = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    fn prompt_agent_path(&self, key: &AgentKey) -> Option<PathBuf> {
        self.prompt
            .overview()?
            .agents
            .iter()
            .find(|agent| agent.key == *key)
            .and_then(|agent| agent.file.as_ref().ok())
            .map(|file| file.path.clone())
    }

    /// Opens an agent in the right-hand inspector on the most helpful tab.
    pub(crate) fn inspect_prompt_agent(&mut self, key: AgentKey, tab: AgentTab) {
        self.prompt.ensure_addition_edit(&key);
        self.prompt.open_agent = Some(key.clone());
        self.prompt.agent_tab = tab;
        self.prompt.open_snapshot = None;
        if tab == AgentTab::History
            && let Some(path) = self.prompt_agent_path(&key)
        {
            self.load_prompt_snapshots(path);
        }
    }

    pub(crate) fn set_prompt_agent_tab(&mut self, tab: AgentTab) {
        self.prompt.agent_tab = tab;
        self.prompt.open_snapshot = None;
        if tab == AgentTab::History
            && let Some(key) = self.prompt.open_agent.clone()
            && let Some(path) = self.prompt_agent_path(&key)
        {
            self.load_prompt_snapshots(path);
        }
    }

    /// Adds a new reusable block, opens it for editing, and saves if connected.
    pub(crate) fn add_prompt_block(&mut self) {
        let id = self.prompt.new_block_id();
        let block = Block {
            id: id.clone(),
            name: String::new(),
            content: String::new(),
            enabled: true,
        };
        self.prompt.draft.blocks.push(block);
        self.prompt
            .block_edits
            .insert(id.clone(), BlockEdit::default());
        self.prompt.open_block = Some(id);
        self.save_prompt();
    }

    /// Toggles whether a block is included in the rendered prompt.
    pub(crate) fn toggle_prompt_block(&mut self, id: &str) {
        if let Some(block) = self.prompt.draft.blocks.iter_mut().find(|b| b.id == id) {
            block.enabled = !block.enabled;
            self.save_prompt();
        }
    }

    /// Moves a block up (`delta = -1`) or down (`delta = 1`).
    pub(crate) fn move_prompt_block(&mut self, id: &str, up: bool) {
        let Some(at) = self.prompt.draft.blocks.iter().position(|b| b.id == id) else {
            return;
        };
        let target = if up {
            at.checked_sub(1)
        } else {
            (at + 1 < self.prompt.draft.blocks.len()).then_some(at + 1)
        };
        if let Some(target) = target {
            self.prompt.draft.blocks.swap(at, target);
            self.save_prompt();
        }
    }

    /// Removes a block and offers an immediate Undo in the outcome bar.
    pub(crate) fn remove_prompt_block(&mut self, id: &str) {
        let Some(at) = self.prompt.draft.blocks.iter().position(|b| b.id == id) else {
            return;
        };
        let removed = self.prompt.draft.blocks.remove(at);
        self.prompt.block_edits.remove(id);
        if self.prompt.open_block.as_deref() == Some(id) {
            self.prompt.open_block = None;
        }
        let label = if removed.name.trim().is_empty() {
            "Untitled block".to_owned()
        } else {
            removed.name.clone()
        };
        self.prompt.deleted_block = Some((at, removed));
        self.outcome = Some(Outcome {
            text: format!("Removed “{label}”"),
            problems: Vec::new(),
            undo: Some(UndoKind::Block),
        });
        self.save_prompt();
    }

    /// Restores the last removed block.
    pub(crate) fn undo_removed_block(&mut self) {
        let Some((at, block)) = self.prompt.deleted_block.take() else {
            return;
        };
        let at = at.min(self.prompt.draft.blocks.len());
        let id = block.id.clone();
        let name = if block.name.trim().is_empty() {
            "Untitled block".to_owned()
        } else {
            block.name.clone()
        };
        self.prompt.block_edits.insert(
            id,
            BlockEdit {
                name: TextEdit::new(&block.name),
                content: TextEdit::new(&block.content),
            },
        );
        self.prompt.draft.blocks.insert(at, block);
        self.outcome = Some(Outcome {
            text: format!("Put back “{name}”"),
            problems: Vec::new(),
            undo: None,
        });
        self.save_prompt();
    }

    /// Turns prompt sync on or off for one agent. If turning on would overwrite an external
    /// file, opens the inspector on Changes instead so the user reviews first.
    pub(crate) fn toggle_prompt_agent(&mut self, key: AgentKey) {
        let Some(agent) = self
            .prompt
            .overview()
            .and_then(|overview| overview.agents.iter().find(|a| a.key == key))
            .cloned()
        else {
            return;
        };
        if agent.enabled {
            self.disable_prompt_agent(key, agent.name);
            return;
        }
        let Ok(file) = &agent.file else {
            return;
        };
        let rendered = render(&self.prompt.draft, &key);
        if file.status == Status::External && !is_up_to_date(file, &rendered) {
            self.inspect_prompt_agent(key, AgentTab::Changes);
            return;
        }
        if rendered.is_empty() {
            self.outcome = Some(Outcome {
                text: "Write a prompt or turn on a block before syncing".into(),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.sync_prompt_requests(vec![SyncRequest {
            agent: key,
            replace: None,
        }]);
    }

    /// Syncs every enabled agent whose file is behind without overwriting drifted files.
    pub(crate) fn sync_all_behind_prompts(&mut self) {
        let Some(overview) = self.prompt.overview() else {
            return;
        };
        let requests: Vec<SyncRequest> = behind_agents(overview, &self.prompt.draft)
            .into_iter()
            .map(|agent| SyncRequest {
                agent: agent.key.clone(),
                replace: None,
            })
            .collect();
        if requests.is_empty() {
            return;
        }
        self.sync_prompt_requests(requests);
    }

    /// Syncs a specific list of agent requests (saving pending edits first when dirty).
    pub(crate) fn sync_prompt_requests(&mut self, requests: Vec<SyncRequest>) {
        if requests.is_empty() || self.prompt.syncing {
            return;
        }
        if !self.is_connected() {
            return;
        }
        let pending = self.prompt.dirty().then(|| self.prompt.draft.clone());
        let agent_names = self.agent_names_map();
        self.prompt.syncing = true;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let outcome = app.sync_prompts(pending, &requests);
            let prompt_overview = app.prompt_overview();
            let app_overview = app.overview();
            (outcome, prompt_overview, app_overview)
        };
        if let Err(error) = self.work(job, move |state, (result, prompt_ov, app_ov), _| {
            state.prompt.syncing = false;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = prompt_ov {
                let open_path = state.open_agent_snapshot_path(&overview);
                state.prompt.apply_loaded(overview, false);
                if let Some(path) = open_path {
                    state.load_prompt_snapshots(path);
                }
            }
            state.outcome = Some(state.prompt_sync_outcome(result, &agent_names));
        }) {
            self.prompt.syncing = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    fn disable_prompt_agent(&mut self, key: AgentKey, name: String) {
        if !self.is_connected() {
            return;
        }
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.disable_prompt(&key);
            let prompt_overview = app.prompt_overview();
            let app_overview = app.overview();
            (result, prompt_overview, app_overview)
        };
        if let Err(error) = self.work(job, move |state, (result, prompt_ov, app_ov), _| {
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = prompt_ov {
                state.prompt.apply_loaded(overview, false);
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: format!("Stopped syncing {name}. Its file stays as it is."),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Takes an agent's file content into the prompt (`Take::Changes`, `Take::Global`, `Take::Agent`).
    pub(crate) fn take_prompt_from(&mut self, key: AgentKey, how: Take, seen: Digest) {
        if self.prompt.syncing || !self.is_connected() {
            return;
        }
        let pending = self.prompt.dirty().then(|| self.prompt.draft.clone());
        let name = self
            .agent_names_map()
            .remove(&key)
            .unwrap_or_else(|| key.0.clone());
        self.prompt.syncing = true;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.take_prompt(pending, &key, how, &seen);
            let prompt_overview = app.prompt_overview();
            let app_overview = app.overview();
            (result, prompt_overview, app_overview)
        };
        if let Err(error) = self.work(job, move |state, (result, prompt_ov, app_ov), _| {
            state.prompt.syncing = false;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = prompt_ov {
                state.prompt.apply_loaded(overview, true);
            }
            state.outcome = Some(match result {
                Ok(undo) => {
                    let kind = state.prompt.record_undo(undo);
                    let text = match how {
                        Take::Changes => format!("Pulled changes from {name} into your prompt"),
                        Take::Global => {
                            format!("Imported {name}'s instructions into global prompt")
                        }
                        Take::Agent => format!("Kept {name}'s instructions as its custom prompt"),
                    };
                    Outcome {
                        text,
                        problems: Vec::new(),
                        undo: Some(kind),
                    }
                }
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.prompt.syncing = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Loads kept snapshots for `path`.
    pub(crate) fn load_prompt_snapshots(&mut self, path: PathBuf) {
        if !self.is_connected() {
            return;
        }
        self.prompt
            .snapshots
            .insert(path.clone(), SnapshotsLoad::Loading);
        let key = path.clone();
        let read_path = path.clone();
        let job = move |app: &am_core::App| {
            app.prompt_snapshots(&read_path)
                .map_err(|error| error.to_string())
        };
        if let Err(error) = self.work(job, move |state, result, _| {
            let loaded = match result {
                Ok(list) => SnapshotsLoad::Ready(list),
                Err(error) => SnapshotsLoad::Failed(error),
            };
            state.prompt.snapshots.insert(key, loaded);
        }) {
            self.prompt
                .snapshots
                .insert(path, SnapshotsLoad::Failed(error.to_string()));
        }
    }

    /// Toggles comparing snapshot at `index`, loading its text on demand.
    pub(crate) fn toggle_snapshot_compare(&mut self, index: usize, snapshot: Snapshot) {
        if self.prompt.open_snapshot == Some(index) {
            self.prompt.open_snapshot = None;
            return;
        }
        self.prompt.open_snapshot = Some(index);
        let Some(digest) = snapshot.digest() else {
            return;
        };
        let cache_key = digest.as_str().to_owned();
        if matches!(
            self.prompt.snapshot_texts.get(&cache_key),
            Some(SnapshotText::Ready(_) | SnapshotText::Loading)
        ) {
            return;
        }
        if !self.is_connected() {
            return;
        }
        self.prompt
            .snapshot_texts
            .insert(cache_key.clone(), SnapshotText::Loading);
        let insert_key = cache_key.clone();
        let job = move |app: &am_core::App| {
            app.read_prompt_snapshot(&snapshot)
                .map_err(|error| error.to_string())
        };
        if let Err(error) = self.work(job, move |state, result, _| {
            let loaded = match result {
                Ok(text) => SnapshotText::Ready(text),
                Err(error) => SnapshotText::Failed(error),
            };
            state.prompt.snapshot_texts.insert(insert_key, loaded);
        }) {
            self.prompt
                .snapshot_texts
                .insert(cache_key, SnapshotText::Failed(error.to_string()));
        }
    }

    /// Restores a snapshot back onto disk with Undo.
    pub(crate) fn restore_prompt_snapshot(&mut self, snapshot: Snapshot, seen: Option<Digest>) {
        if self.prompt.syncing || !self.is_connected() {
            return;
        }
        let path = snapshot.path().to_path_buf();
        self.prompt.syncing = true;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.restore_prompt_snapshot(&snapshot, seen.as_ref());
            let prompt_overview = app.prompt_overview();
            let app_overview = app.overview();
            (result, prompt_overview, app_overview)
        };
        if let Err(error) = self.work(job, move |state, (result, prompt_ov, app_ov), _| {
            state.prompt.syncing = false;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = prompt_ov {
                state.prompt.apply_loaded(overview, false);
            }
            state.load_prompt_snapshots(path);
            state.outcome = Some(match result {
                Ok(undo) => {
                    let kind = state.prompt.record_undo(undo);
                    Outcome {
                        text: "Restored snapshot".into(),
                        problems: Vec::new(),
                        undo: Some(kind),
                    }
                }
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.prompt.syncing = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Undoes the last disk-changing prompt operation (sync, take, or snapshot restore).
    pub(crate) fn undo_prompt(&mut self, token: u64) {
        let Some((stored, undo)) = self.prompt.last_undo.take() else {
            return;
        };
        if stored != token {
            self.prompt.last_undo = Some((stored, undo));
            return;
        }
        if !self.is_connected() {
            return;
        }
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.undo_prompt(undo);
            let prompt_overview = app.prompt_overview();
            let app_overview = app.overview();
            (result, prompt_overview, app_overview)
        };
        if let Err(error) = self.work(job, move |state, (result, prompt_ov, app_ov), _| {
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = prompt_ov {
                let open_path = state.open_agent_snapshot_path(&overview);
                state.prompt.apply_loaded(overview, true);
                if let Some(path) = open_path {
                    state.load_prompt_snapshots(path);
                }
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: "Undone".into(),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    fn agent_names_map(&self) -> BTreeMap<AgentKey, String> {
        self.prompt
            .overview()
            .map(|overview| {
                overview
                    .agents
                    .iter()
                    .map(|agent| (agent.key.clone(), agent.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn prompt_sync_outcome(
        &mut self,
        result: Result<PromptOutcome, Error>,
        names: &BTreeMap<AgentKey, String>,
    ) -> Outcome {
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => return Outcome::failed(&error),
        };
        let problems: Vec<String> = outcome
            .failed
            .iter()
            .map(|failure| {
                let name = names
                    .get(&failure.agent)
                    .map_or(failure.agent.0.as_str(), String::as_str);
                format!("{name}: {}", failure.error)
            })
            .collect();
        let count = outcome.synced.len();
        let undo = (count > 0).then(|| self.prompt.record_undo(outcome.undo));
        let text = match count {
            0 => "Nothing was synced".into(),
            1 => {
                let name = names
                    .get(&outcome.synced[0])
                    .map_or(outcome.synced[0].0.as_str(), String::as_str);
                format!("Synced {name}")
            }
            n => format!("Synced {}", several(n, "agent", "agents")),
        };
        Outcome {
            text,
            problems,
            undo,
        }
    }
}

/// The rendered global prompt without any agent-specific addition.
pub(crate) fn render_global(prompt: &Prompt) -> String {
    render(prompt, &AgentKey(String::new()))
}

/// Whether `file` on disk already matches `rendered` (ignoring BOM/line endings/trailing blanks).
pub(crate) fn is_up_to_date(file: &am_core::prompts::FileState, rendered: &str) -> bool {
    let Some(disk) = file.disk.text() else {
        return false;
    };
    normalize(disk) == normalize(rendered)
}

/// Whether another agent that is on uses the same file and has its text in it. Two agents with
/// different texts can't both be in sync there, so syncing one would only undo the other.
fn file_is_taken(agent: &PromptAgent, overview: &PromptOverview, prompt: &Prompt) -> bool {
    let Ok(file) = &agent.file else {
        return false;
    };
    let mut others = overview.agents.iter().filter(|other| other.enabled);
    others.any(|other| {
        file.same_file_as.contains(&other.key)
            && other
                .file
                .as_ref()
                .is_ok_and(|file| is_up_to_date(file, &render(prompt, &other.key)))
    })
}

/// Whether an agent is enabled, behind the current prompt, and can be synced cleanly.
fn is_behind(agent: &PromptAgent, prompt: &Prompt) -> bool {
    if !agent.enabled {
        return false;
    }
    let Ok(file) = &agent.file else {
        return false;
    };
    let rendered = render(prompt, &agent.key);
    if rendered.is_empty() {
        return false;
    }
    match file.status {
        Status::NotSynced => true,
        Status::Synced => !is_up_to_date(file, &rendered),
        Status::Drifted | Status::External => false,
    }
}

/// All agents that a one-click Sync all can update right now.
pub(crate) fn behind_agents<'a>(
    overview: &'a PromptOverview,
    prompt: &Prompt,
) -> Vec<&'a PromptAgent> {
    overview
        .agents
        .iter()
        .filter(|agent| is_behind(agent, prompt) && !file_is_taken(agent, overview, prompt))
        .collect()
}

/// Effective status taking live unsaved edits in `prompt` into account.
pub(crate) fn live_status(agent: &PromptAgent, prompt: &Prompt) -> Status {
    let Ok(file) = &agent.file else {
        return Status::NotSynced;
    };
    if file.status == Status::Synced {
        let rendered = render(prompt, &agent.key);
        if !is_up_to_date(file, &rendered) {
            return Status::NotSynced;
        }
    }
    file.status
}

/// Parts that make up the shared global prompt, with their labels and token estimates.
pub(crate) struct BudgetPart {
    pub(crate) label: String,
    pub(crate) tokens: usize,
}

pub(crate) fn budget_parts(prompt: &Prompt) -> Vec<BudgetPart> {
    let mut parts = Vec::new();
    let base = normalize(&prompt.base);
    if !base.is_empty() {
        parts.push(BudgetPart {
            label: "Base instructions".into(),
            tokens: estimate_tokens(&base),
        });
    }
    for block in &prompt.blocks {
        if !block.enabled {
            continue;
        }
        let text = normalize(&block.content);
        if text.is_empty() {
            continue;
        }
        let label = if block.name.trim().is_empty() {
            "Untitled block".into()
        } else {
            block.name.clone()
        };
        parts.push(BudgetPart {
            label,
            tokens: estimate_tokens(&text),
        });
    }
    parts
}

/// Replaces the user's home prefix with `~` for clean path display.
pub(crate) fn compact_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Formats an integer with thousands commas (e.g. `4,000`).
pub(crate) fn format_number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, ch) in digits.chars().rev().enumerate() {
        if at > 0 && at % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub(crate) fn part_label(part: &Part, prompt: &Prompt, agent_name: &str) -> String {
    match part {
        Part::Base => "Base instructions".into(),
        Part::Block(id) => prompt
            .blocks
            .iter()
            .find(|block| block.id == *id)
            .map(|block| {
                if block.name.trim().is_empty() {
                    "Untitled block".into()
                } else {
                    block.name.clone()
                }
            })
            .unwrap_or_else(|| "block".into()),
        Part::Addition => format!("{agent_name}'s custom prompt"),
    }
}

fn normalize(text: &str) -> String {
    const BOM: char = '\u{feff}';
    let text = text.replace("\r\n", "\n");
    let text = text.strip_prefix(BOM).unwrap_or(&text);
    text.trim_end_matches(|c: char| c.is_whitespace() || c == BOM)
        .trim_start_matches('\n')
        .to_owned()
}
