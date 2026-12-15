//! Lister (F3): a separate window that shows a file as text, hex or image.

use crate::theme::Palette;
use egui::{Align2, Color32, FontId, Key, PointerButton, Rect, Sense, Stroke, ViewportBuilder, ViewportId, pos2, vec2};
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use unicode_segmentation::UnicodeSegmentation;

const TEXT_CAP: u64 = 32 * 1024 * 1024;
const HEX_ROW_BYTES: u64 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Text,
    Hex,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TextPosition {
    line: usize,
    byte: usize,
}

#[derive(Clone, Copy)]
enum CopyFormat {
    Text,
    Hex,
}

fn push_hex_byte(text: &mut String, byte: u8) {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    text.push(DIGITS[(byte >> 4) as usize] as char);
    text.push(DIGITS[(byte & 0x0F) as usize] as char);
}

fn hex_values(bytes: &[u8]) -> String {
    let mut text = String::with_capacity((bytes.len() * 3).saturating_sub(1));
    for (i, &byte) in bytes.iter().enumerate() {
        if i != 0 {
            text.push(' ');
        }
        push_hex_byte(&mut text, byte);
    }
    text
}

fn find_match(line: &str, needle: &str) -> Option<Range<usize>> {
    let start = line.to_lowercase().find(needle)?;
    let end = start + needle.len();
    if line.is_ascii() {
        return Some(start..end);
    }
    let mut offset = 0;
    let mut first = None;
    for (byte, ch) in line.char_indices() {
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if start < offset {
            let first = *first.get_or_insert(byte);
            if end <= offset {
                return Some(first..byte + ch.len_utf8());
            }
        }
    }
    None
}

pub fn is_image(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "ico" | "webp" | "tif" | "tiff")
}

pub fn read_head(p: &Path, n: u64) -> std::io::Result<Vec<u8>> {
    read_prefix(&mut File::open(p)?, n)
}

fn read_prefix(file: &mut File, limit: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    file.take(limit).read_to_end(&mut buf)?;
    Ok(buf)
}

pub struct ViewerFile {
    file: File,
    size: u64,
    head: Vec<u8>,
}

impl ViewerFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::read(File::open(path)?)
    }

    pub fn read(mut file: File) -> io::Result<Self> {
        let size = file.metadata()?.len();
        let head = read_prefix(&mut file, TEXT_CAP)?;
        Ok(Self { file, size, head })
    }
}

pub fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    let sample = &bytes[..bytes.len().min(8192)];
    let ctrl = sample.iter().filter(|&&b| b == 0 || (b < 9) || (b > 13 && b < 32 && b != 27)).count();
    ctrl * 20 > sample.len().max(1)
}

/// Decodes text with BOM detection; UTF-8 if valid, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    crate::ini::decode_text(bytes).replace("\r\n", "\n").replace('\r', "\n")
}

fn encoding_name(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        "UTF-16 LE"
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        "UTF-16 BE"
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        "UTF-8 (BOM)"
    } else if std::str::from_utf8(bytes).is_ok() {
        "UTF-8"
    } else {
        "ANSI (Windows-1252)"
    }
}

fn caption_colors(pal: &Palette, system_theme: Option<egui::Theme>) -> Option<(Color32, Color32)> {
    let system_dark = system_theme.map(|theme| theme == egui::Theme::Dark);
    (system_dark != Some(pal.dark)).then_some((pal.face, pal.text))
}

/// A Lister window. Its state is shared with a deferred viewport so the
/// window repaints independently of the main window.
pub struct ViewerWindow {
    id: ViewportId,
    state: Arc<Mutex<Viewer>>,
    title_dark: Option<bool>,
}

impl ViewerWindow {
    pub fn open(id: u64, path: PathBuf, file: ViewerFile, pal: &Palette) -> ViewerWindow {
        let viewer = Viewer::new(ViewportId::from_hash_of(("lister", id)), path, file, pal.clone());
        ViewerWindow { id: viewer.id, state: Arc::new(Mutex::new(viewer)), title_dark: None }
    }

    pub fn viewport_id(&self) -> ViewportId {
        self.id
    }

    pub fn take_open_error(&self) -> Option<(PathBuf, io::Error)> {
        self.state.lock().unwrap().open_error.take()
    }

    pub fn replace_file(&mut self, path: PathBuf, file: ViewerFile) {
        self.state.lock().unwrap().load(path, file);
    }

    /// Keeps the window alive for this frame. Returns false once it was closed.
    pub fn show(&mut self, ctx: &egui::Context, pal: &Palette) -> bool {
        let title = {
            let mut v = self.state.lock().unwrap();
            if v.closed {
                return false;
            }
            v.pal = pal.clone();
            format!("Lister - [{}]", v.path.display())
        };
        let builder = ViewportBuilder::default().with_title(title.clone()).with_inner_size([960.0, 720.0]).with_min_inner_size([320.0, 200.0]);
        let colors = caption_colors(pal, ctx.system_theme());
        let state = self.state.clone();
        ctx.show_viewport_deferred(self.id, builder, move |ui, class| {
            let mut viewer = state.lock().unwrap();
            if class == egui::ViewportClass::Deferred {
                // The active caption can retain the system background after a theme change.
                crate::win::set_title_bar_by_title(&title, viewer.pal.dark, colors);
            }
            viewer.ui(ui);
        });
        if !ctx.embed_viewports() && self.title_dark != Some(pal.dark) {
            self.title_dark = Some(pal.dark);
            let theme = if pal.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            ctx.send_viewport_cmd_to(self.id, egui::ViewportCommand::SetTheme(theme));
        }
        true
    }
}

pub struct Viewer {
    id: ViewportId,
    pal: Palette,
    closed: bool,
    path: PathBuf,
    mode: Mode,
    size: u64,
    head: Vec<u8>,
    truncated: bool,
    lines: Vec<String>,
    encoding: &'static str,
    wrap: bool,
    /// Wrapped display lines: (source line, start byte, end byte).
    visual: Vec<(usize, usize, usize)>,
    visual_cols: usize,
    top: usize,
    sel: Option<(TextPosition, TextPosition)>,
    hex_sel: Option<(u64, u64)>,
    image: Option<Result<(egui::TextureHandle, [usize; 2]), String>>,
    fit: bool,
    find: String,
    find_open: bool,
    find_focus: bool,
    found: Option<(TextPosition, TextPosition)>,
    message: String,
    open_error: Option<(PathBuf, io::Error)>,
    file: File,
    hex_cache: (u64, Vec<u8>),
}

impl Viewer {
    fn new(id: ViewportId, path: PathBuf, source: ViewerFile, pal: Palette) -> Viewer {
        let mut v = Viewer {
            id,
            pal,
            closed: false,
            path,
            mode: Mode::Text,
            size: 0,
            head: Vec::new(),
            truncated: false,
            lines: Vec::new(),
            encoding: "",
            wrap: true,
            visual: Vec::new(),
            visual_cols: 0,
            top: 0,
            sel: None,
            hex_sel: None,
            image: None,
            fit: true,
            find: String::new(),
            find_open: false,
            find_focus: false,
            found: None,
            message: String::new(),
            open_error: None,
            file: source.file,
            hex_cache: (u64::MAX, Vec::new()),
        };
        v.set_preview(source.size, source.head);
        v
    }

    fn load(&mut self, path: PathBuf, source: ViewerFile) {
        self.path = path;
        self.file = source.file;
        self.set_preview(source.size, source.head);
    }

    fn set_preview(&mut self, size: u64, head: Vec<u8>) {
        self.size = size;
        self.head = head;
        self.truncated = self.size > self.head.len() as u64;
        self.hex_cache = (u64::MAX, Vec::new());
        self.image = None;
        self.top = 0;
        self.sel = None;
        self.hex_sel = None;
        self.found = None;
        self.message.clear();
        self.mode = if is_image(&self.path) {
            Mode::Image
        } else if looks_binary(&self.head) {
            Mode::Hex
        } else {
            Mode::Text
        };
        self.decode_text();
    }

    fn decode_text(&mut self) {
        self.encoding = encoding_name(&self.head);
        let text = decode(&self.head);
        self.lines = text.split('\n').map(str::to_owned).collect();
        self.visual_cols = 0;
    }

    fn next_file(&mut self, ctx: &egui::Context, delta: isize) {
        let Some(dir) = self.path.parent() else { return };
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort_by(|a, b| crate::format::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
        if let Some(i) = files.iter().position(|p| *p == self.path) {
            let j = i as isize + delta;
            if j >= 0 && (j as usize) < files.len() {
                let path = files.swap_remove(j as usize);
                match ViewerFile::open(&path) {
                    Ok(file) => self.load(path, file),
                    Err(error) => {
                        self.open_error = Some((path, error));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                }
            }
        }
    }

    fn rewrap(&mut self, cols: usize) {
        if cols == self.visual_cols && !self.visual.is_empty() {
            return;
        }
        self.visual_cols = cols;
        self.visual.clear();
        for (line, text) in self.lines.iter().enumerate() {
            let has_tabs = self.wrap && text.contains('\t');
            if !self.wrap || (text.len() <= cols && !has_tabs) {
                self.visual.push((line, 0, text.len()));
                continue;
            }
            if text.is_ascii() && !has_tabs {
                for start in (0..text.len()).step_by(cols) {
                    self.visual.push((line, start, (start + cols).min(text.len())));
                }
                continue;
            }
            let mut start = 0;
            let mut width = 0;
            for (byte, grapheme) in text.grapheme_indices(true) {
                let columns = if grapheme == "\t" { 4 } else { 1 };
                if width + columns > cols {
                    self.visual.push((line, start, byte));
                    start = byte;
                    width = 0;
                }
                width += columns;
            }
            self.visual.push((line, start, text.len()));
        }
    }

    fn hex_bytes(&mut self, offset: u64, len: usize) -> &[u8] {
        if offset.saturating_add(len as u64) <= self.head.len() as u64 {
            return &self.head[offset as usize..offset as usize + len];
        }
        let block = offset / 65536 * 65536;
        if self.hex_cache.0 != block {
            let mut buf = vec![0u8; 65536 + 4096];
            let n = self.file.seek(SeekFrom::Start(block))
                .and_then(|_| self.file.read(&mut buf)).unwrap_or(0);
            buf.truncate(n);
            self.hex_cache = (block, buf);
        }
        let start = (offset - block) as usize;
        let data = &self.hex_cache.1;
        data.get(start..).map(|data| &data[..len.min(data.len())]).unwrap_or_default()
    }

    fn find_next(&mut self, backwards: bool) {
        if self.find.is_empty() {
            return;
        }
        let needle = self.find.to_lowercase();
        let start = self.found.map_or_else(|| self.visual.get(self.top).map_or(0, |row| row.0), |(pos, _)| pos.line);
        let n = self.lines.len();
        for k in 1..=n {
            let i = if backwards { (start + n - k % n) % n } else { (start + k) % n };
            let i = if self.found.is_none() && k == 1 && !backwards { start } else { i };
            if let Some(range) = find_match(&self.lines[i], &needle) {
                let selection = (TextPosition { line: i, byte: range.start }, TextPosition { line: i, byte: range.end });
                self.found = Some(selection);
                self.sel = Some(selection);
                if let Some(v) = self.visual.iter().position(|&(li, s, e)| li == i && (s..e).contains(&range.start)) {
                    self.top = v.saturating_sub(5);
                }
                self.message.clear();
                return;
            }
        }
        self.message = format!("\"{}\" not found", self.find);
    }

    fn selected_text_range(&self) -> Option<Range<TextPosition>> {
        let (a, b) = self.sel?;
        (a != b).then(|| a.min(b)..a.max(b))
    }

    fn selected_text(&self) -> Option<String> {
        let Range { start, end } = self.selected_text_range()?;
        if start.line == end.line {
            return Some(self.lines[start.line][start.byte..end.byte].to_owned());
        }
        let first = &self.lines[start.line][start.byte..];
        let last = &self.lines[end.line][..end.byte];
        let middle = &self.lines[start.line + 1..end.line];
        let capacity = first.len() + last.len() + middle.iter().map(String::len).sum::<usize>() + 2 * (end.line - start.line);
        let mut text = String::with_capacity(capacity);
        text.push_str(first);
        for line in middle {
            text.push_str("\r\n");
            text.push_str(line);
        }
        text.push_str("\r\n");
        text.push_str(last);
        Some(text)
    }

    fn selected_source_bytes(&self) -> Option<&[u8]> {
        use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

        let Range { start, end } = self.selected_text_range()?;
        let (encoding, bytes) = match Encoding::for_bom(&self.head) {
            Some((encoding, bom_len)) => {
                let bytes = &self.head[bom_len..];
                if encoding == UTF_8 && std::str::from_utf8(bytes).is_err() {
                    // The text decoder falls back to Windows-1252 after an invalid UTF-8 BOM.
                    let (encoding, bom_len) = Encoding::for_bom(bytes).unwrap_or((WINDOWS_1252, 0));
                    (encoding, &bytes[bom_len..])
                } else {
                    (encoding, bytes)
                }
            }
            None => (if self.encoding == "UTF-8" { UTF_8 } else { WINDOWS_1252 }, self.head.as_slice()),
        };
        let utf16 = encoding == UTF_16LE || encoding == UTF_16BE;
        let unit_width = if utf16 { 2 } else { 1 };
        let low = usize::from(encoding == UTF_16BE);
        let newline = |unit: &[u8]| {
            if utf16 && unit[1 - low] != 0 { None } else { Some(unit[low]) }
        };

        // Text positions count UTF-8 bytes after decoding and normalizing newlines.
        let mut line = 0;
        let mut line_start = 0;
        let mut source_offset = |position: TextPosition| {
            while line < position.line {
                let separator = bytes[line_start..].chunks_exact(unit_width)
                    .position(|unit| matches!(newline(unit), Some(b'\r' | b'\n')))?;
                line_start += separator * unit_width;
                let is_cr = newline(&bytes[line_start..line_start + unit_width]) == Some(b'\r');
                line_start += unit_width;
                if is_cr && bytes.get(line_start..line_start + unit_width).and_then(newline) == Some(b'\n') {
                    line_start += unit_width;
                }
                line += 1;
            }
            let text = &self.lines[position.line];
            if position.line + 1 == self.lines.len() && position.byte == text.len() {
                return Some(bytes.len());
            }
            let prefix = &text[..position.byte];
            let byte_in_line = if utf16 {
                prefix.encode_utf16().count() * 2
            } else if encoding == UTF_8 {
                position.byte
            } else {
                prefix.chars().count()
            };
            Some((line_start + byte_in_line).min(bytes.len()))
        };
        bytes.get(source_offset(start)?..source_offset(end)?)
    }

    fn selected_hex_range(&self) -> Option<Range<u64>> {
        let (a, b) = self.hex_sel?;
        (a != b).then(|| a.min(b)..a.max(b))
    }

    fn read_hex_selection(&mut self, range: Range<u64>) -> std::io::Result<Cow<'_, [u8]>> {
        if range.end <= self.head.len() as u64 {
            return Ok(Cow::Borrowed(&self.head[range.start as usize..range.end as usize]));
        }
        let file = &mut self.file;
        file.seek(SeekFrom::Start(range.start))?;
        let mut bytes = vec![0; (range.end - range.start) as usize];
        file.read_exact(&mut bytes)?;
        Ok(Cow::Owned(bytes))
    }

    fn copy_hex_selection(&mut self, ctx: &egui::Context, format: CopyFormat) {
        let Some(range) = self.selected_hex_range() else { return };
        // The text clipboard requires one contiguous string, up to three times the raw size in Hex.
        if range.end - range.start > TEXT_CAP {
            self.message = "Select up to 32 MiB to copy".into();
            ctx.request_repaint();
            return;
        }
        let (encoding, bom_len) = encoding_rs::Encoding::for_bom(&self.head).unwrap_or_else(|| {
            let encoding = if self.encoding == "UTF-8" { encoding_rs::UTF_8 } else { encoding_rs::WINDOWS_1252 };
            (encoding, 0)
        });
        let starts_at_zero = range.start == 0;
        let bytes = match self.read_hex_selection(range) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.message = format!("Could not copy selection ({error})");
                ctx.request_repaint();
                return;
            }
        };
        let text = match format {
            CopyFormat::Hex => hex_values(&bytes),
            CopyFormat::Text => {
                let bytes = if starts_at_zero && bytes.len() >= bom_len { &bytes[bom_len..] } else { &bytes };
                let decoded = encoding.decode_without_bom_handling(bytes).0;
                decoded.chars().map(|ch| if ch.is_control() && !matches!(ch, '\r' | '\n' | '\t') { '.' } else { ch }).collect()
            }
        };
        ctx.copy_text(text);
        if !self.message.is_empty() {
            self.message.clear();
            ctx.request_repaint();
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context, format: CopyFormat) {
        match (self.mode, format) {
            (Mode::Hex, format) => self.copy_hex_selection(ctx, format),
            (_, CopyFormat::Text) => {
                if let Some(text) = self.selected_text() {
                    ctx.copy_text(text);
                }
            }
            (Mode::Text, CopyFormat::Hex) => {
                if let Some(bytes) = self.selected_source_bytes() {
                    ctx.copy_text(hex_values(bytes));
                }
            }
            (Mode::Image, CopyFormat::Hex) => {}
        }
    }

    fn copy_context_menu(&mut self, response: &egui::Response) {
        let layout = crate::menu::Layout::new(&response.ctx);
        egui::Popup::context_menu(response).frame(layout.frame(&response.ctx)).show(|ui| {
            let has_selection = if self.mode == Mode::Hex { self.selected_hex_range().is_some() } else { self.selected_text_range().is_some() };
            for (label, shortcut, format) in [
                ("Copy as text", "Ctrl+C", CopyFormat::Text),
                ("Copy as hexadecimal", "Ctrl+Shift+C", CopyFormat::Hex),
            ] {
                if layout.button(ui, has_selection, label, shortcut).clicked() {
                    self.copy_selection(ui.ctx(), format);
                    ui.close();
                }
            }
        });
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.closed = true;
        // The main window drops the viewport on its next frame.
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// Draws the viewer window contents (deferred viewport callback).
    fn ui(&mut self, ui: &mut egui::Ui) {
        let pal = &self.pal.clone();
        {
            let ctx = ui.ctx().clone();
            let copy = if self.find_focus || ctx.text_edit_focused() || egui::Popup::is_any_open(&ctx) {
                None
            } else {
                ctx.input(|i| {
                    if i.modifiers.ctrl && i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::C) {
                        Some(CopyFormat::Hex)
                    } else if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
                        Some(CopyFormat::Text)
                    } else {
                        None
                    }
                })
            };
            if ctx.input(|i| i.viewport().close_requested()) {
                self.close(&ctx);
                return;
            }
            self.handle_keys(&ctx);
            if self.closed {
                return;
            }
            egui::Panel::top("lister-bar")
                .frame(egui::Frame::new().fill(pal.bar).inner_margin(egui::Margin::symmetric(6, 4)))
                .show(ui, |ui| self.top_bar(ui));
            egui::Panel::bottom("lister-status")
                .frame(egui::Frame::new().fill(pal.face).inner_margin(egui::Margin::symmetric(6, 3)))
                .show(ui, |ui| self.status(ui));
            if self.find_open {
                egui::Panel::bottom("lister-find")
                    .frame(egui::Frame::new().fill(pal.face).inner_margin(egui::Margin::symmetric(6, 4)))
                    .show(ui, |ui| self.find_bar(ui));
            }
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, pal.list_bg);
                match self.mode {
                    Mode::Text => self.draw_text(ui, rect, pal),
                    Mode::Hex => self.draw_hex(ui, rect, pal),
                    Mode::Image => self.draw_image(ui, rect, pal),
                }
            });
            if let Some(format) = copy {
                self.copy_selection(&ctx, format);
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.find_focus || egui::Popup::is_any_open(ctx) {
            return;
        }
        let typing = ctx.text_edit_focused();
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        let mods = ctx.input(|i| i.modifiers);
        if pressed(Key::Escape) {
            if self.find_open {
                self.find_open = false;
            } else {
                self.close(ctx);
            }
        }
        if typing {
            return;
        }
        if pressed(Key::Num1) {
            self.mode = Mode::Text;
        }
        if pressed(Key::Num3) {
            self.mode = Mode::Hex;
        }
        if pressed(Key::Num4) && is_image(&self.path) {
            self.mode = Mode::Image;
        }
        if pressed(Key::W) && !mods.ctrl {
            self.wrap = !self.wrap;
            self.visual_cols = 0;
        }
        if pressed(Key::N) && !mods.ctrl {
            self.next_file(ctx, 1);
        }
        if pressed(Key::P) && !mods.ctrl {
            self.next_file(ctx, -1);
        }
        if pressed(Key::F7) || (mods.ctrl && pressed(Key::F)) {
            self.find_open = true;
            self.find_focus = true;
        }
        if pressed(Key::F3) {
            self.find_next(mods.shift);
        }
        if mods.ctrl && pressed(Key::A) {
            if self.mode == Mode::Hex {
                self.hex_sel = Some((0, self.size));
            } else if let Some(last) = self.lines.last() {
                self.sel = Some((TextPosition { line: 0, byte: 0 }, TextPosition { line: self.lines.len() - 1, byte: last.len() }));
            }
        }
        if pressed(Key::F) && !mods.ctrl && self.mode == Mode::Image {
            self.fit = !self.fit;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.mode, Mode::Text, "1 Text");
            ui.selectable_value(&mut self.mode, Mode::Hex, "3 Hex");
            if is_image(&self.path) {
                ui.selectable_value(&mut self.mode, Mode::Image, "4 Image");
            }
            ui.separator();
            if ui.selectable_label(self.wrap, "W Wrap").clicked() {
                self.wrap = !self.wrap;
                self.visual_cols = 0;
            }
            if ui.button("F7 Find").clicked() {
                self.find_open = true;
                self.find_focus = true;
            }
            ui.separator();
            if ui.button("P Prev file").clicked() {
                self.next_file(ui.ctx(), -1);
            }
            if ui.button("N Next file").clicked() {
                self.next_file(ui.ctx(), 1);
            }
            if self.mode == Mode::Image && ui.selectable_label(self.fit, "F Fit").clicked() {
                self.fit = !self.fit;
            }
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let total = match self.mode {
                Mode::Text => self.visual.len().max(1),
                _ => 1,
            };
            let pct = if total > 1 { self.top * 100 / total } else { 0 };
            ui.label(format!(
                "{}   {} bytes   {}   {}%{}",
                self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                crate::format::thousands(self.size),
                if self.mode == Mode::Text { self.encoding } else { "" },
                pct,
                if self.truncated && self.mode == Mode::Text { "   (first 32 MB shown; use Hex for the rest)" } else { "" }
            ));
            if !self.message.is_empty() {
                ui.label(egui::RichText::new(&self.message).color(Color32::from_rgb(0xD0, 0x40, 0x30)));
            }
        });
    }

    fn find_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Find:");
            let resp = ui.add(crate::text_edit::field(&mut self.find, 300.0));
            if self.find_focus {
                resp.request_focus();
                self.find_focus = false;
            }
            let find = crate::dialogs::action_button(ui, "Find next (F3)", 0.0, true);
            let find = ui.add(find);
            let close = ui.button("Close").clicked();
            if !close && (find.clicked() || crate::dialogs::default_enter(ui)) {
                self.found = None;
                self.find_next(false);
            }
            if close {
                self.find_open = false;
            }
        });
    }

    fn draw_text(&mut self, ui: &mut egui::Ui, rect: Rect, pal: &Palette) {
        let font = FontId::monospace(13.0);
        let (cw, lh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let inner = rect.shrink2(vec2(6.0, 4.0));
        let cols = ((inner.width() - 14.0) / cw).floor().max(10.0) as usize;
        self.rewrap(cols);
        let rows = (inner.height() / lh).floor().max(1.0) as usize;
        let total = self.visual.len();
        let content = self.scroll(ui, rect, rows, total, lh, pal);
        let inner = inner.intersect(content);
        let resp = ui.interact(content, egui::Id::unique(("lister-text", self.id)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Text);
        self.update_text_selection(ui, &resp, inner, &font, lh);
        self.copy_context_menu(&resp);
        let painter = ui.painter().with_clip_rect(inner);
        let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        for r in 0..=rows {
            let vi = self.top + r;
            let Some(&(line, start, end)) = self.visual.get(vi) else { break };
            let y = inner.top() + r as f32 * lh;
            let text = &self.lines[line][start..end];
            let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), pal.text);
            let row_start = TextPosition { line, byte: start };
            let row_end = TextPosition { line, byte: end };
            for (range, color, extend_newline) in [(sel, pal.cursor_fill, true), (self.found, Color32::from_rgb(0xFF, 0xD8, 0x4A), false)] {
                if let Some((a, b)) = range && a <= row_end && b > row_start {
                    let x = |byte| inner.left() + galley.pos_from_cursor(egui::text::CCursor::new(text[..byte - start].chars().count())).left();
                    let left = x(a.max(row_start).byte);
                    let newline = extend_newline && b.line > line && end == self.lines[line].len();
                    let right = x(b.min(row_end).byte) + if newline { cw } else { 0.0 };
                    if right > left {
                        painter.rect_filled(Rect::from_min_max(pos2(left, y), pos2(right, y + lh)), 0.0, color);
                    }
                }
            }
            painter.galley(pos2(inner.left(), y), galley, pal.text);
        }
    }

    fn update_text_selection(&mut self, ui: &egui::Ui, resp: &egui::Response, inner: Rect, font: &FontId, lh: f32) {
        let primary = PointerButton::Primary;
        let pressed = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_pressed(primary));
        let dragged = resp.dragged_by(primary) || resp.drag_stopped_by(primary);
        let double_clicked = resp.double_clicked_by(primary);
        if !pressed && !dragged && !double_clicked && !resp.clicked_by(primary) {
            return;
        }
        let Some(pointer) = resp.interact_pointer_pos() else { return };
        let Some(current) = self.text_position_at(ui, pointer, inner, font, lh, double_clicked) else { return };
        if double_clicked {
            self.sel = self.lines[current.line].split_word_bound_indices()
                .find(|(s, word)| (*s..*s + word.len()).contains(&current.byte))
                .map(|(byte, word)| (TextPosition { byte, ..current }, TextPosition { byte: byte + word.len(), ..current }));
        } else if pressed || dragged {
            let anchor = if pressed {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
                if origin == pointer { current } else { self.text_position_at(ui, origin, inner, font, lh, false).unwrap_or(current) }
            } else {
                self.sel.map_or(current, |(anchor, _)| anchor)
            };
            self.sel = Some((anchor, current));
        } else {
            self.sel = None;
        }
    }

    fn text_position_at(&self, ui: &egui::Ui, pointer: egui::Pos2, inner: Rect, font: &FontId, lh: f32, word: bool) -> Option<TextPosition> {
        let row = ((pointer.y - inner.top()).clamp(0.0, inner.height().max(0.0)) / lh) as usize;
        let &(line, start, end) = self.visual.get((self.top + row).min(self.visual.len().saturating_sub(1)))?;
        let text = &self.lines[line][start..end];
        let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), self.pal.text);
        let mut byte = 0;
        if let Some(row) = galley.rows.first() {
            let x = pointer.x - inner.left() - row.pos.x;
            if word && !(0.0..row.size.x).contains(&x) {
                return None;
            }
            let mut column = row.char_at(x);
            if word && row.x_offset(column) > x {
                column.0 = column.0.saturating_sub(1);
            }
            byte = text.char_indices().nth(column.0).map_or(text.len(), |(byte, _)| byte);
            if !word
                && let Some((left, grapheme)) = text.grapheme_indices(true).take_while(|(left, _)| *left < byte).last()
                && byte < left + grapheme.len()
            {
                let right = left + grapheme.len();
                let x_at = |byte| row.x_offset(egui::text::CharIndex(text[..byte].chars().count()));
                byte = if x < (x_at(left) + x_at(right)) / 2.0 { left } else { right };
            }
        }
        Some(TextPosition { line, byte: start + byte })
    }

    fn scroll(&mut self, ui: &mut egui::Ui, rect: Rect, rows: usize, total: usize, lh: f32, pal: &Palette) -> Rect {
        let max_top = total.saturating_sub(rows);
        if ui.rect_contains_pointer(rect) {
            let lines = crate::ui::wheel_lines(ui, lh, rows);
            if lines != 0 {
                let step = lines.unsigned_abs();
                self.top = if lines > 0 { self.top.saturating_sub(step) } else { self.top + step };
            }
        }
        if !ui.ctx().text_edit_focused() && !egui::Popup::is_any_open(ui.ctx()) {
            ui.input(|i| {
                if i.key_pressed(Key::ArrowDown) {
                    self.top += 1;
                }
                if i.key_pressed(Key::ArrowUp) {
                    self.top = self.top.saturating_sub(1);
                }
                if i.key_pressed(Key::PageDown) || i.key_pressed(Key::Space) {
                    self.top += rows.saturating_sub(1).max(1);
                }
                if i.key_pressed(Key::PageUp) {
                    self.top = self.top.saturating_sub(rows.saturating_sub(1).max(1));
                }
                if i.key_pressed(Key::Home) {
                    self.top = 0;
                }
                if i.key_pressed(Key::End) {
                    self.top = max_top;
                }
            });
        }
        self.top = self.top.min(max_top);

        if max_top == 0 {
            return rect;
        }
        let track = Rect::from_min_max(pos2(rect.right() - crate::ui::COMPACT_SCROLL_W, rect.top()), rect.max);
        let id = egui::Id::unique(("lister-scroll", self.id));
        if let Some(top) = crate::ui::scroll_track(ui, pal, id, track, total, rows, true, self.top) {
            self.top = top;
        }
        Rect::from_min_max(rect.min, pos2(track.left(), rect.bottom()))
    }

    fn draw_hex(&mut self, ui: &mut egui::Ui, rect: Rect, pal: &Palette) {
        let font = FontId::monospace(13.0);
        let (cw, lh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let inner = rect.shrink2(vec2(6.0, 4.0));
        let rows = (inner.height() / lh).floor().max(1.0) as usize;
        let total = self.size.div_ceil(HEX_ROW_BYTES) as usize;
        let inner = inner.intersect(self.scroll(ui, rect, rows, total, lh, pal));
        if total == 0 || !inner.is_positive() {
            return;
        }

        let address_width = (u64::BITS - (self.size - 1).leading_zeros()).div_ceil(4).max(8) as usize;
        let hex_column = address_width + 2;
        let ascii_column = hex_column + HEX_ROW_BYTES as usize * 3 + 2;
        let hex_x = inner.left() + hex_column as f32 * cw;
        let ascii_x = inner.left() + ascii_column as f32 * cw;
        let data_rect = Rect::from_min_max(pos2(hex_x, inner.top()), pos2(ascii_x + HEX_ROW_BYTES as f32 * cw, inner.bottom())).intersect(inner);
        if data_rect.is_positive() {
            let response = ui.interact(data_rect, egui::Id::unique(("lister-hex", self.id)), Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Text);
            let primary = PointerButton::Primary;
            let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_pressed(primary));
            let dragging = response.dragged_by(primary) || response.drag_stopped_by(primary);
            if (pressed || dragging) && let Some(pointer) = response.interact_pointer_pos() {
                let byte_at = |point: egui::Pos2| {
                    let row = ((point.y - inner.top()).clamp(0.0, inner.height()) / lh) as u64;
                    let column = if point.x >= ascii_x {
                        ((point.x - ascii_x) / cw).round()
                    } else {
                        (((point.x - hex_x) / cw + 2.0) / 3.0).floor()
                    }.clamp(0.0, HEX_ROW_BYTES as f32) as u64;
                    ((self.top as u64 + row) * HEX_ROW_BYTES).saturating_add(column).min(self.size)
                };
                let end = byte_at(pointer);
                let anchor = if pressed || response.drag_started_by(primary) {
                    byte_at(ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer))
                } else {
                    self.hex_sel.map_or(end, |(anchor, _)| anchor)
                };
                self.hex_sel = Some((anchor, end));
            } else if response.clicked_by(primary) {
                self.hex_sel = None;
            }
            self.copy_context_menu(&response);
        }

        let selection = self.selected_hex_range();
        let painter = ui.painter().with_clip_rect(inner);
        for r in 0..=rows {
            let row = self.top + r;
            if row >= total {
                break;
            }
            let off = row as u64 * HEX_ROW_BYTES;
            let bytes = self.hex_bytes(off, HEX_ROW_BYTES as usize);
            let mut line = format!("{off:0address_width$X}  ");
            for (i, b) in bytes.iter().enumerate() {
                push_hex_byte(&mut line, *b);
                line.push(if i == 7 { '-' } else { ' ' });
            }
            for _ in bytes.len()..HEX_ROW_BYTES as usize {
                line.push_str("   ");
            }
            line.push_str("  ");
            line.extend(bytes.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }));
            let pos = pos2(inner.left(), inner.top() + r as f32 * lh);
            let galley = painter.layout_no_wrap(line, font.clone(), pal.text);
            if let Some(selected) = &selection {
                let count = bytes.len() as u64;
                let start = selected.start.saturating_sub(off).min(count) as usize;
                let end = selected.end.saturating_sub(off).min(count) as usize;
                if start < end {
                    let x = |ch| pos.x + galley.pos_from_cursor(egui::text::CCursor::new(ch)).left();
                    let highlight = |from, to| painter.rect_filled(
                        Rect::from_min_max(pos2(x(from), pos.y), pos2(x(to), pos.y + lh)), 0.0, pal.cursor_fill,
                    );
                    for byte in start..end {
                        let col = hex_column + 3 * byte;
                        highlight(col, col + 2);
                    }
                    highlight(ascii_column + start, ascii_column + end);
                }
            }
            painter.galley(pos, galley, pal.text);
        }
    }

    fn draw_image(&mut self, ui: &mut egui::Ui, rect: Rect, pal: &Palette) {
        if self.image.is_none() {
            let decoded = (|| {
                self.file.rewind()?;
                let mut reader = image::ImageReader::new(BufReader::new(&mut self.file));
                if let Ok(format) = image::ImageFormat::from_path(&self.path) {
                    reader.set_format(format);
                }
                reader.with_guessed_format()?.decode()
            })();
            self.image = Some(match decoded {
                Ok(img) => {
                    let img = img.to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    let tex = ui.ctx().load_texture(
                        format!("lister:{}", self.path.display()),
                        egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                    Ok((tex, size))
                }
                Err(e) => Err(e.to_string()),
            });
        }
        match self.image.as_ref().unwrap() {
            Ok((tex, [w, h])) => {
                let (w, h) = (*w as f32, *h as f32);
                let scale = if self.fit { (rect.width() / w).min(rect.height() / h).min(1.0) } else { 1.0 };
                let r = Rect::from_center_size(rect.center(), vec2(w * scale, h * scale));
                // Checkerboard behind transparent images.
                ui.painter().rect_filled(r, 0.0, if pal.dark { Color32::from_gray(40) } else { Color32::from_gray(235) });
                ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, pal.border), egui::StrokeKind::Outside);
                ui.painter().text(
                    rect.left_bottom() + vec2(8.0, -8.0),
                    Align2::LEFT_BOTTOM,
                    format!("{} x {}   {:.0}%", w as u32, h as u32, scale * 100.0),
                    FontId::proportional(12.0),
                    pal.text_dim,
                );
            }
            Err(e) => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("Cannot display image: {e}"), FontId::proportional(13.0), pal.error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};

    fn frame(viewer: &mut Viewer, ctx: &egui::Context, screen: Rect, scale: f32, events: Vec<Event>) -> egui::FullOutput {
        let mut input = RawInput { screen_rect: Some(screen), events, ..Default::default() };
        input.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(input, |ui| viewer.ui(ui));
        output.textures_delta.clear();
        output
    }

    fn char_position(frame: &egui::FullOutput, text: &str, chars: usize) -> egui::Pos2 {
        let shape = frame.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        }).unwrap();
        let cursor = shape.galley.pos_from_cursor(egui::text::CCursor::new(chars));
        shape.pos + cursor.center().to_vec2()
    }

    fn mouse_button(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn key_press(key: Key, modifiers: Modifiers) -> Vec<Event> {
        [true, false].into_iter().map(|pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }).collect()
    }

    #[test]
    fn lister_selects_and_copies_the_same_hex_bytes_from_either_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.bin");
        let bytes = b"0123456789abcdefghijklmnopqrstuvwx";
        std::fs::write(&path, bytes).unwrap();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(780.0, 340.0));
        let pal = Palette::light();
        let byte_point = |frame: &egui::FullOutput, offset: usize, ascii: bool| {
            let row = format!("{:08X}  ", offset / 16 * 16);
            let shape = frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(&row) => Some(t),
                _ => None,
            }).unwrap();
            let ch = if ascii { 60 + offset % 16 } else { 10 + 3 * (offset % 16) };
            shape.pos + shape.galley.pos_from_cursor(egui::text::CCursor::new(ch)).center().to_vec2()
        };

        for (start_ascii, end_ascii, reverse, scale) in [
            (false, false, false, 1.0), (true, true, true, 1.5), (true, false, false, 2.0), (false, true, true, 1.5),
        ] {
            let ctx = egui::Context::default();
            let file = ViewerFile::open(&path).unwrap();
            let mut viewer = Viewer::new(ViewportId::ROOT, path.clone(), file, pal.clone());
            viewer.mode = Mode::Hex;
            let draw = |viewer: &mut Viewer, events| frame(viewer, &ctx, screen, scale, events);
            let first = draw(&mut viewer, vec![]);
            let (start, end) = if reverse { (22, 6) } else { (6, 22) };
            let anchor = byte_point(&first, start, start_ascii);
            let head = byte_point(&first, end, end_ascii);
            draw(&mut viewer, vec![Event::PointerMoved(anchor), mouse_button(anchor, true)]);
            draw(&mut viewer, vec![Event::PointerMoved(head)]);
            let selected = draw(&mut viewer, vec![mouse_button(head, false)]);
            assert_eq!(viewer.selected_hex_range(), Some(6..22));
            for ascii in [false, true] {
                let point = byte_point(&selected, 8, ascii) + vec2(1.0, 0.0);
                assert!(selected.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                    if r.fill == pal.cursor_fill && r.rect.contains(point))), "selection in ascii={ascii}");
            }

            let copied = draw(&mut viewer, vec![Event::Copy]);
            assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text)
                if text == "6789abcdefghijkl")));
            let mods = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };
            let copied = draw(&mut viewer, std::iter::once(Event::ModifiersChanged(mods)).chain(key_press(Key::C, mods)).collect());
            assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text)
                if text == "36 37 38 39 61 62 63 64 65 66 67 68 69 6A 6B 6C")));
        }
    }

    #[test]
    fn lister_copies_hex_selection_outside_the_text_preview() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.bin");
        let offset = 65_534;
        let mut bytes = vec![0; offset];
        bytes.extend(b"caf\xe9\0\r\nLast");
        std::fs::write(&path, &bytes).unwrap();
        let ctx = egui::Context::default();
        let file = ViewerFile::open(&path).unwrap();
        let mut viewer = Viewer::new(ViewportId::ROOT, path, file, Palette::light());
        viewer.head.truncate(16);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(780.0, 340.0));
        viewer.hex_sel = Some((viewer.size, offset as u64));
        let copied = frame(&mut viewer, &ctx, screen, 1.0, vec![Event::Copy]);
        assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text)
            if text == "café.\r\nLast")));

        let select_all = std::iter::once(Event::ModifiersChanged(Modifiers::CTRL)).chain(key_press(Key::A, Modifiers::CTRL)).collect();
        frame(&mut viewer, &ctx, screen, 1.0, select_all);
        assert_eq!(viewer.selected_hex_range(), Some(0..bytes.len() as u64));
    }

    #[test]
    fn lister_selects_partial_lines_and_unicode_words() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.txt");
        let first = "alpha Привет delta";
        let second = "\tline TWO end";
        std::fs::write(&path, format!("{first}\n{second}\n")).unwrap();
        let ctx = egui::Context::default();
        let pal = Palette::light();
        let file = ViewerFile::open(&path).unwrap();
        let mut viewer = Viewer::new(ViewportId::ROOT, path, file, pal.clone());
        viewer.wrap = false;
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(580.0, 340.0));
        let draw = |viewer: &mut Viewer, events| frame(viewer, &ctx, screen, 1.5, events);
        let output = draw(&mut viewer, vec![]);
        let a = char_position(&output, first, 2);
        let b = char_position(&output, second, 7);

        for (start, end) in [(a, b), (b, a)] {
            draw(&mut viewer, vec![Event::PointerMoved(start), mouse_button(start, true)]);
            draw(&mut viewer, vec![Event::PointerMoved(end)]);
            let selected = draw(&mut viewer, vec![mouse_button(end, false)]);
            let expected = "pha Привет delta\r\n\tline T";
            assert_eq!(viewer.selected_text().as_deref(), Some(expected));
            assert!(selected.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.fill == pal.cursor_fill && (r.rect.left() - a.x).abs() < 0.7 && r.rect.y_range().contains(a.y))));
            assert!(selected.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.fill == pal.cursor_fill && (r.rect.right() - b.x).abs() < 0.7 && r.rect.y_range().contains(b.y))));
            let copied = draw(&mut viewer, vec![Event::Copy]);
            assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == expected)));
        }
        draw(&mut viewer, vec![Event::PointerMoved(a), mouse_button(a, true), Event::PointerMoved(b)]);
        draw(&mut viewer, vec![mouse_button(b, false)]);
        assert_eq!(viewer.selected_text().as_deref(), Some("pha Привет delta\r\n\tline T"));

        let word = char_position(&output, first, 9);
        for _ in 0..2 {
            draw(&mut viewer, vec![Event::PointerMoved(word), mouse_button(word, true)]);
            draw(&mut viewer, vec![mouse_button(word, false)]);
        }
        assert_eq!(viewer.selected_text().as_deref(), Some("Привет"));

        let copied = draw(&mut viewer, [Event::ModifiersChanged(Modifiers::CTRL)].into_iter().chain(key_press(Key::A, Modifiers::CTRL)).chain([Event::Copy]).collect());
        let expected = format!("{first}\r\n{second}\r\n");
        assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == &expected)));
    }

    #[test]
    fn lister_copies_across_visual_wraps_without_adding_newlines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wrapped.txt");
        let text: String = (0..12).map(|i| format!("e\u{301}🧪 alpha{i:02} ")).collect();
        std::fs::write(&path, &text).unwrap();
        let ctx = egui::Context::default();
        let file = ViewerFile::open(&path).unwrap();
        let mut viewer = Viewer::new(ViewportId::ROOT, path, file, Palette::light());
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(450.0, 340.0));
        let draw = |viewer: &mut Viewer, events| frame(viewer, &ctx, screen, 2.0, events);
        let output = draw(&mut viewer, vec![]);
        let (_, start, wrap_at) = viewer.visual[0];
        let (_, next_start, next_end) = viewer.visual[1];
        assert_eq!(wrap_at, next_start);
        let first = &text[start..wrap_at];
        let second = &text[next_start..next_end];
        let point = char_position(&output, first, 2);
        let stop = second.grapheme_indices(true).nth(5).unwrap().0;
        let last = char_position(&output, second, second[..stop].chars().count());
        draw(&mut viewer, vec![Event::PointerMoved(point), mouse_button(point, true)]);
        draw(&mut viewer, vec![Event::PointerMoved(last)]);
        draw(&mut viewer, vec![mouse_button(last, false)]);

        let end = next_start + stop;
        assert_eq!(viewer.selected_text().as_deref(), Some(&text["e\u{301}".len()..end]));
        let line = "İ 🧪 Привет";
        assert_eq!(&line[find_match(line, "привет").unwrap()], "Привет");
    }

    #[test]
    fn lister_text_context_menu_copies_text_and_original_hex_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.txt");
        std::fs::write(&path, b"acaf\xe9\nNextz").unwrap();
        let ctx = egui::Context::default();
        let file = ViewerFile::open(&path).unwrap();
        let mut viewer = Viewer::new(ViewportId::ROOT, path, file, Palette::light());
        viewer.sel = Some((TextPosition { line: 1, byte: 4 }, TextPosition { line: 0, byte: 1 }));
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(580.0, 340.0));
        let draw = |viewer: &mut Viewer, events| frame(viewer, &ctx, screen, 1.0, events);
        let initial = draw(&mut viewer, vec![]);
        let anchor = char_position(&initial, "acafé", 3);

        for (label, expected) in [("Copy as text", "café\r\nNext"), ("Copy as hexadecimal", "63 61 66 E9 0A 4E 65 78 74")] {
            let right_button = |pressed| Event::PointerButton {
                pos: anchor, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE,
            };
            draw(&mut viewer, vec![Event::PointerMoved(anchor)]);
            draw(&mut viewer, vec![right_button(true)]);
            draw(&mut viewer, vec![right_button(false)]);
            let menu = draw(&mut viewer, vec![]);
            let item = menu.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing menu item {label}"));
            draw(&mut viewer, vec![Event::PointerMoved(item), mouse_button(item, true)]);
            let copied = draw(&mut viewer, vec![mouse_button(item, false)]);
            assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text)
                if text == expected)), "{label}");
        }

        let mods = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };
        let copied = draw(&mut viewer, std::iter::once(Event::ModifiersChanged(mods)).chain(key_press(Key::C, mods)).collect());
        assert!(copied.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text)
            if text == "63 61 66 E9 0A 4E 65 78 74")));
    }

    #[test]
    fn lister_text_hex_selection_preserves_utf16_bytes_and_mixed_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.txt");
        let selected = "é\r\nx\ry\n🧪";
        for big_endian in [false, true] {
            let encode = |text: &str| text.encode_utf16().flat_map(|unit| if big_endian { unit.to_be_bytes() } else { unit.to_le_bytes() }).collect::<Vec<_>>();
            let mut bytes = if big_endian { vec![0xFE, 0xFF] } else { vec![0xFF, 0xFE] };
            bytes.extend(encode(&format!("🧬{selected}!")));
            std::fs::write(&path, bytes).unwrap();
            let file = ViewerFile::open(&path).unwrap();
            let mut viewer = Viewer::new(ViewportId::ROOT, path.clone(), file, Palette::light());
            viewer.sel = Some((TextPosition { line: 0, byte: "🧬".len() }, TextPosition { line: 3, byte: "🧪".len() }));
            assert_eq!(viewer.selected_source_bytes(), Some(encode(selected).as_slice()));
        }
    }

    #[test]
    fn lister_scrollbar_drags_text_and_hex_without_selecting_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.txt");
        std::fs::write(&path, "A line in the file\n".repeat(1_000)).unwrap();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(520.0, 340.0));
        let pal = Palette::light();

        for (mode, scale) in [(Mode::Text, 1.0), (Mode::Text, 1.5), (Mode::Hex, 2.0)] {
            let ctx = egui::Context::default();
            let file = ViewerFile::open(&path).unwrap();
            let mut viewer = Viewer::new(ViewportId::ROOT, path.clone(), file, pal.clone());
            viewer.mode = mode;
            let selection = Some((TextPosition { line: 1, byte: 0 }, TextPosition { line: 3, byte: 2 }));
            viewer.sel = selection;
            let hex_selection = Some((12, 32));
            if mode == Mode::Hex {
                viewer.hex_sel = hex_selection;
            }
            let frame = |viewer: &mut Viewer, events| frame(viewer, &ctx, screen, scale, events);
            let key = |key| key_press(key, Modifiers::NONE);
            let button = mouse_button;

            frame(&mut viewer, key(Key::End));
            let last = viewer.top;
            assert!(last > 0);
            let at_top = frame(&mut viewer, key(Key::Home));
            let find_rect = |color| {
                at_top.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == color && r.rect.width() <= 12.0 => Some(r.rect),
                    _ => None,
                }).unwrap()
            };
            let track = find_rect(pal.scrollbar_track);
            let thumb = find_rect(pal.scrollbar_thumb);
            let start = pos2(track.left() + 2.0, thumb.top() + 2.0);

            frame(&mut viewer, vec![Event::PointerMoved(start), button(start, true)]);
            frame(&mut viewer, vec![button(start, false)]);
            assert_eq!(viewer.top, 0);

            frame(&mut viewer, vec![button(start, true)]);
            frame(&mut viewer, vec![Event::PointerMoved(start + vec2(0.0, 8.0))]);
            let rail_height = track.height() - 2.0 * (thumb.top() - track.top());
            let expected = (8.0 * last as f32 / (rail_height - thumb.height())).round() as usize;
            assert_eq!(viewer.top, expected, "{mode:?} at {scale}x");

            let outside = pos2(track.left() - 50.0, track.bottom() + 10.0);
            frame(&mut viewer, vec![Event::PointerMoved(outside)]);
            assert_eq!(viewer.top, last);
            frame(&mut viewer, vec![button(outside, false)]);
            assert_eq!(viewer.sel, selection);
            assert_eq!(viewer.hex_sel, if mode == Mode::Hex { hex_selection } else { None });

            let wheel_at = track.center();
            frame(&mut viewer, vec![
                Event::PointerMoved(wheel_at),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, 1.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ]);
            assert!(viewer.top < last);
        }
    }

    #[test]
    fn caption_uses_both_palette_colors_when_windows_uses_a_different_theme() {
        let light = Palette::light();
        let dark = Palette::dark();
        assert_eq!(caption_colors(&light, Some(egui::Theme::Dark)), Some((light.face, light.text)));
        assert_eq!(caption_colors(&dark, Some(egui::Theme::Light)), Some((dark.face, dark.text)));
        assert_eq!(caption_colors(&light, Some(egui::Theme::Light)), None);
        assert_eq!(caption_colors(&dark, Some(egui::Theme::Dark)), None);
        assert_eq!(caption_colors(&light, None), Some((light.face, light.text)));
    }

    #[test]
    fn binary_detection_and_decoding() {
        assert!(!looks_binary(b"hello\r\nworld\t!"));
        assert!(looks_binary(&[0u8, 1, 2, 3, 0, 0, 5, 6, 7, 0]));
        assert!(!looks_binary(&[0xFF, 0xFE, b'a', 0]));
        assert_eq!(decode(b"a\r\nb\rc"), "a\nb\nc");
        assert_eq!(encoding_name(&[0xEF, 0xBB, 0xBF, b'x']), "UTF-8 (BOM)");
        assert_eq!(encoding_name(b"caf\xe9"), "ANSI (Windows-1252)");
        assert!(is_image(Path::new("a.PNG")));
        assert!(!is_image(Path::new("a.txt")));
    }
}
