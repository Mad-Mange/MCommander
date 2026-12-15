//! Shared editing menu for single-line text fields.

use egui::{Context, Event, Id, Key, Modifiers, Popup, Response, TextEdit, Ui, Widget};

pub fn field(text: &mut String, width: f32) -> Field<'_> {
    custom(TextEdit::singleline(text).desired_width(width))
}

pub fn custom(edit: TextEdit<'_>) -> Field<'_> {
    Field { edit, id: None, password: false, menu_enabled: true }
}

pub struct Field<'a> {
    edit: TextEdit<'a>,
    id: Option<Id>,
    password: bool,
    menu_enabled: bool,
}

impl Field<'_> {
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self.edit = self.edit.id(id);
        self
    }

    pub fn hint_text(mut self, hint: &'static str) -> Self {
        self.edit = self.edit.hint_text(hint);
        self
    }

    pub fn password(mut self) -> Self {
        self.password = true;
        self.edit = self.edit.password(true);
        self
    }

    pub fn menu_enabled(mut self, enabled: bool) -> Self {
        self.menu_enabled = enabled;
        self
    }
}

pub fn menu_open(ctx: &Context, id: Id) -> bool {
    Popup::is_id_open(ctx, id.with("context-menu"))
}

pub fn request_menu(ctx: &Context, id: Id) {
    ctx.data_mut(|data| data.insert_temp(id.with("open-context-menu"), true));
}

fn keyboard_request(ui: &Ui, id: Id) -> bool {
    if !ui.memory(|m| m.has_focus(id)) || Popup::is_any_open(ui.ctx()) {
        return false;
    }
    ui.input_mut(|input| {
        let mut open = false;
        input.events.retain(|event| {
            if let Event::Key { key, pressed: true, repeat, modifiers, .. } = event
                && ((*key == Key::Menu && modifiers.is_none())
                    || (matches!(key, Key::Menu | Key::F10) && modifiers.shift_only()))
            {
                open |= !repeat;
                return false;
            }
            true
        });
        open
    })
}

impl Widget for Field<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        if !self.menu_enabled || !ui.is_enabled() {
            return ui.add(self.edit);
        }
        let id = self.id.unwrap_or_else(|| ui.next_auto_id());
        let menu_id = id.with("context-menu");
        let open = menu_open(ui.ctx(), id);
        let requested = ui.data_mut(|data| data.remove_temp::<bool>(id.with("open-context-menu"))).unwrap_or(false);
        let keyboard_open = requested || keyboard_request(ui, id);
        let edit_key = id.with("context-edit");
        let edit_action = ui.data_mut(|data| data.remove_temp::<Option<(Option<egui::text::CCursorRange>, Event)>>(edit_key)).flatten();

        // Dispatch only to the owning editor, after application shortcuts have run.
        let saved_events = (open || edit_action.is_some()).then(|| ui.input_mut(|i| std::mem::take(&mut i.events)));
        if let Some((selection, event)) = edit_action {
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(selection);
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            ui.input_mut(|i| i.events.push(event));
        }

        // TextEdit starts a selection on any mouse press. Preserve it on a secondary press.
        let secondary = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary) && !i.pointer.primary_down());
        let preserve = secondary && TextEdit::load_state(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range()).is_some_and(|range| !range.is_empty());
        let saved_pointer = preserve.then(|| ui.input_mut(|i| std::mem::take(&mut i.pointer)));
        let (mut output, text) = self.edit.show_returning_text(ui);
        let mut resp = output.response.response;
        if let Some(pointer) = saved_pointer {
            ui.input_mut(|i| i.pointer = pointer);
            resp = ui.ctx().read_response(id).unwrap_or(resp);
        }
        if let Some(events) = saved_events {
            ui.input_mut(|i| i.events = events);
        }
        if !open && !keyboard_open && !resp.secondary_clicked() {
            return resp;
        }

        let state_id = menu_id.with("state");
        let (selection, keyboard, mut focus_first, can_undo) = if keyboard_open || resp.secondary_clicked() {
            let selection = output.state.cursor.char_range();
            let can_undo = output.state.undoer().has_undo(&(selection.unwrap_or_default(), text.as_str().to_owned()));
            (selection, keyboard_open, keyboard_open, can_undo)
        } else {
            ui.data(|data| data.get_temp(state_id)).unwrap_or_default()
        };
        let layout = crate::menu::Layout::new(ui.ctx());
        let mut popup = Popup::context_menu(&resp).id(menu_id).frame(layout.frame(ui.ctx()));
        if keyboard {
            popup = popup.anchor(&resp);
        }
        if keyboard_open {
            popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        let action = popup.show(|ui| {
            let focus = !ui.is_sizing_pass() && std::mem::take(&mut focus_first);
            menu(ui, &layout, can_undo, selection.is_some_and(|r| !r.is_empty()), !text.as_str().is_empty(), self.password, focus)
        }).and_then(|menu| menu.inner);
        if menu_open(ui.ctx(), id) {
            ui.data_mut(|data| data.insert_temp(state_id, (selection, keyboard, focus_first, can_undo)));
        } else if let Some(event) = action {
            if matches!(event, Event::Cut | Event::Paste(_) | Event::Key { key: Key::Delete, .. }) {
                let mut undoer = output.state.undoer();
                undoer.add_undo(&(selection.unwrap_or_default(), text.as_str().to_owned()));
                output.state.set_undoer(undoer);
                output.state.store(ui.ctx(), id);
            }
            ui.data_mut(|data| data.insert_temp(edit_key, Some((selection, event))));
            resp.request_focus();
            ui.ctx().request_repaint();
        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            output.state.cursor.set_char_range(selection);
            output.state.store(ui.ctx(), id);
            resp.request_focus();
        }
        resp
    }
}

fn menu(ui: &mut Ui, layout: &crate::menu::Layout, can_undo: bool, selected: bool, has_text: bool, password: bool, mut focus_first: bool) -> Option<Event> {
    let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let mut button = |ui: &mut Ui, enabled, label, shortcut| {
        let response = layout.button(ui, enabled, label, shortcut);
        if enabled && std::mem::take(&mut focus_first) {
            response.request_focus();
        }
        response.clicked()
    };
    let mut action = button(ui, can_undo, "Undo", "Ctrl+Z").then(|| key(Key::Z, Modifiers::COMMAND));
    ui.separator();
    if button(ui, selected && !password, "Cut", "Ctrl+X") {
        action = Some(Event::Cut);
    }
    if button(ui, selected && !password, "Copy", "Ctrl+C") {
        action = Some(Event::Copy);
    }
    if button(ui, crate::win::clipboard_has_text(), "Paste", "Ctrl+V") {
        action = crate::win::clipboard_text().map(|text| Event::Paste(text.replace("\r\n", "\n")));
    }
    if button(ui, selected, "Delete", "Del") {
        action = Some(key(Key::Delete, Modifiers::NONE));
    }
    ui.separator();
    if button(ui, has_text, "Select All", "Ctrl+A") {
        action = Some(key(Key::A, Modifiers::COMMAND));
    }
    if action.is_some() {
        ui.close();
    }
    action
}
