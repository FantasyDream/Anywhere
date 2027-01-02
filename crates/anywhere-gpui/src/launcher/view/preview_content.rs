//! Cross-platform pure-Rust / GPUI built-in file and clipboard preview.
use super::*;
use std::{
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

const MAX_TEXT_PREVIEW_BYTES: usize = 256 * 1024;
const MAX_IMAGE_PREVIEW_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_EDGE_PX: u32 = 1280;
const MAX_DIRECTORY_ENTRIES: usize = 200;
const BINARY_SNIFF_BYTES: usize = 4096;

#[derive(Clone)]
pub(super) struct DirectoryPreviewEntry {
    pub(super) name: String,
    pub(super) is_dir: bool,
    pub(super) size: Option<u64>,
}

#[derive(Clone)]
pub(super) struct FilePreviewSummary {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) is_dir: bool,
    pub(super) size: Option<u64>,
}

#[derive(Clone)]
pub(super) enum BuiltinPreviewBody {
    Image {
        image: Arc<gpui_kit::RenderImage>,
    },
    Text {
        text: String,
        truncated: bool,
        monospace: bool,
    },
    Directory {
        entries: Vec<DirectoryPreviewEntry>,
        truncated: bool,
    },
    Files {
        items: Vec<FilePreviewSummary>,
    },
    Metadata {
        extension: Option<String>,
        size: Option<u64>,
    },
}

pub(super) struct BuiltinPreview {
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) meta: Vec<String>,
    pub(super) body: BuiltinPreviewBody,
}

impl BuiltinPreview {
    pub(super) fn icon(&self) -> IconName {
        match &self.body {
            BuiltinPreviewBody::Image { .. } => IconName::Image,
            BuiltinPreviewBody::Text { .. } => IconName::FileText,
            BuiltinPreviewBody::Directory { .. } => IconName::Folder,
            BuiltinPreviewBody::Files { .. } => IconName::Files,
            BuiltinPreviewBody::Metadata { .. } => IconName::File,
        }
    }

    pub(super) fn copyable_text(&self) -> Option<&str> {
        match &self.body {
            BuiltinPreviewBody::Text { text, .. } => Some(text.as_str()),
            _ => None,
        }
    }
}

pub(super) fn load_builtin_preview(
    preview: &crate::host::PreviewFile,
) -> anyhow::Result<BuiltinPreview> {
    anyhow::ensure!(!preview.paths.is_empty(), "no preview target available");
    if preview.paths.len() > 1 {
        let items: Vec<FilePreviewSummary> = preview
            .paths
            .iter()
            .map(|raw| {
                let path = Path::new(raw);
                let metadata = std::fs::metadata(path).ok();
                let is_dir = metadata.as_ref().is_some_and(|meta| meta.is_dir());
                let size = metadata
                    .as_ref()
                    .filter(|meta| meta.is_file())
                    .map(|meta| meta.len());
                FilePreviewSummary {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| raw.clone()),
                    path: format_path_middle_truncated(raw),
                    is_dir,
                    size,
                }
            })
            .collect();
        let title = if preview.title.trim().is_empty() {
            format!("{} items", items.len())
        } else {
            preview.title.clone()
        };
        return Ok(BuiltinPreview {
            title,
            subtitle: format!("{} items", items.len()),
            meta: vec![format!("{} files", items.len())],
            body: BuiltinPreviewBody::Files { items },
        });
    }

    let raw_path = &preview.paths[0];
    let path = PathBuf::from(raw_path);
    let metadata = std::fs::metadata(&path)?;
    let display_name = if !preview.title.trim().is_empty() {
        preview.title.clone()
    } else {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| raw_path.clone())
    };
    let subtitle = format_path_middle_truncated(raw_path);

    if metadata.is_dir() {
        let mut entries = Vec::new();
        let mut truncated = false;
        if let Ok(read_dir) = std::fs::read_dir(&path) {
            for entry in read_dir.flatten() {
                if entries.len() >= MAX_DIRECTORY_ENTRIES {
                    truncated = true;
                    break;
                }
                let entry_meta = entry.metadata().ok();
                let is_dir = entry_meta.as_ref().is_some_and(|meta| meta.is_dir());
                let size = entry_meta
                    .as_ref()
                    .filter(|meta| meta.is_file())
                    .map(|meta| meta.len());
                entries.push(DirectoryPreviewEntry {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    is_dir,
                    size,
                });
            }
        }
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let count_meta = if truncated {
            format!("{}+ items", entries.len())
        } else {
            format!("{} items", entries.len())
        };
        return Ok(BuiltinPreview {
            title: display_name,
            subtitle,
            meta: vec![count_meta],
            body: BuiltinPreviewBody::Directory { entries, truncated },
        });
    }

    let size = metadata.len();
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase());
    let mut meta = vec![format_byte_size(size)];
    if let Some(ext_label) = ext.as_deref() {
        meta.push(ext_label.to_ascii_uppercase());
    }

    if ext.as_deref().is_some_and(is_supported_image_extension) && size <= MAX_IMAGE_PREVIEW_BYTES {
        if let Some((image, width, height)) = decode_preview_image(&path) {
            meta.push(format!("{width} × {height}"));
            return Ok(BuiltinPreview {
                title: display_name,
                subtitle,
                meta,
                body: BuiltinPreviewBody::Image { image },
            });
        }
    }

    if let Some((text, truncated)) = read_preview_text(&path, size) {
        let line_count = text.lines().count().max(1);
        meta.push(format!("{line_count} L"));
        let monospace = ext.as_deref().is_some_and(is_code_or_structured_extension);
        return Ok(BuiltinPreview {
            title: display_name,
            subtitle,
            meta,
            body: BuiltinPreviewBody::Text {
                text,
                truncated,
                monospace,
            },
        });
    }

    Ok(BuiltinPreview {
        title: display_name,
        subtitle,
        meta,
        body: BuiltinPreviewBody::Metadata {
            extension: ext,
            size: Some(size),
        },
    })
}

fn is_supported_image_extension(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff"
    )
}

fn is_code_or_structured_extension(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "c"
            | "cc"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "html"
            | "css"
            | "scss"
            | "sql"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "lock"
            | "arb"
            | "csv"
            | "tsv"
            | "log"
    )
}

fn decode_preview_image(path: &Path) -> Option<(Arc<gpui_kit::RenderImage>, u32, u32)> {
    let decoded = image::open(path).ok()?;
    let width = decoded.width();
    let height = decoded.height();
    if width == 0 || height == 0 {
        return None;
    }
    let resized = if width > MAX_IMAGE_EDGE_PX || height > MAX_IMAGE_EDGE_PX {
        decoded.resize(
            MAX_IMAGE_EDGE_PX,
            MAX_IMAGE_EDGE_PX,
            image::imageops::FilterType::Triangle,
        )
    } else {
        decoded
    };
    let mut bgra = resized.to_rgba8();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frame = image::Frame::new(bgra);
    Some((
        Arc::new(gpui_kit::RenderImage::new(smallvec::smallvec![frame])),
        width,
        height,
    ))
}

fn read_preview_text(path: &Path, total_size: u64) -> Option<(String, bool)> {
    let mut file = File::open(path).ok()?;
    let mut bytes = Vec::with_capacity((total_size as usize).min(MAX_TEXT_PREVIEW_BYTES));
    (&mut file)
        .take((MAX_TEXT_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let truncated = bytes.len() > MAX_TEXT_PREVIEW_BYTES;
    if truncated {
        bytes.truncate(MAX_TEXT_PREVIEW_BYTES);
    }
    let sample_len = bytes.len().min(BINARY_SNIFF_BYTES);
    if bytes[..sample_len].contains(&0) {
        return None;
    }
    // Trim incomplete trailing UTF-8 sequence when truncated mid-character.
    let text = match std::str::from_utf8(&bytes) {
        Ok(valid) => valid.to_owned(),
        Err(error) if truncated && error.valid_up_to() > 0 => {
            String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned()
        }
        Err(_) => return None,
    };
    Some((text, truncated))
}

fn format_byte_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

impl LauncherView {
    pub(super) fn render_preview_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.preview.open {
            return None;
        }
        let scale = self.reading_scale();
        let preview = self.preview.content.as_ref();
        let header = self.render_preview_header(preview, scale, cx);
        let body = self.render_preview_body(preview, scale);
        let footer = self.render_preview_footer(preview, scale, cx);

        Some(
            div()
                .id("builtin-preview-backdrop")
                .test_support()
                .absolute()
                .inset_0()
                .p(px(metrics::SPACE_XL))
                .bg(theme::window_base().opacity(0.62))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_preview(cx);
                        this.focus_active_editor(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("builtin-preview-panel")
                        .test_support()
                        .size_full()
                        .rounded(px(metrics::CARD_RADIUS))
                        .bg(theme::action_menu_surface())
                        .border(px(metrics::DIVIDER_WIDTH))
                        .border_color(theme::control_border())
                        .shadow_lg()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(header)
                        .child(body)
                        .child(footer),
                )
                .into_any_element(),
        )
    }

    fn render_preview_header(
        &self,
        preview: Option<&BuiltinPreview>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = preview
            .map(|item| item.title.clone())
            .unwrap_or_else(|| l10n::preview(self.locale));
        let subtitle = preview
            .map(|item| item.subtitle.clone())
            .unwrap_or_default();
        let icon = preview.map(BuiltinPreview::icon).unwrap_or(IconName::File);
        let meta = preview.map(|item| item.meta.clone()).unwrap_or_default();
        div()
            .flex_none()
            .px(px(metrics::SPACE_XL))
            .py(px(metrics::SPACE_MD))
            .border_b(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .child(
                Icon::new(icon)
                    .size(px(metrics::ICON_SIZE * scale))
                    .text_color(theme::secondary()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .body_text_scaled(scale)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                            .child(title),
                    )
                    .when(!subtitle.is_empty(), |col| {
                        col.child(
                            div()
                                .truncate()
                                .caption_text_scaled(scale)
                                .text_color(theme::muted())
                                .child(subtitle),
                        )
                    }),
            )
            .children(meta.into_iter().map(|badge| {
                div()
                    .flex_none()
                    .px(px(metrics::SPACE_SM))
                    .py(px(metrics::KEYCAP_PADDING_Y))
                    .rounded(px(metrics::PILL_RADIUS))
                    .bg(theme::control_surface())
                    .caption_text_scaled(scale)
                    .text_color(theme::secondary())
                    .child(badge)
            }))
            .child(
                div()
                    .id("builtin-preview-close")
                    .test_support()
                    .role(gpui_kit::Role::Button)
                    .aria_label(l10n::close(self.locale))
                    .flex_none()
                    .p(px(metrics::SPACE_XS))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_color(theme::muted())
                    .hover(|style| style.bg(theme::hover()).text_color(theme::primary()))
                    .child(Icon::new(IconName::X).size(px(metrics::ICON_SIZE * scale)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_preview(cx);
                        this.focus_active_editor(window, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_preview_body(&self, preview: Option<&BuiltinPreview>, scale: f32) -> AnyElement {
        let Some(item) = preview else {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(metrics::SPACE_SM))
                .text_color(theme::secondary())
                .caption_text_scaled(scale)
                .child(Spinner::new().xsmall().color(theme::accent()))
                .child(l10n::loading(self.locale))
                .into_any_element();
        };
        match &item.body {
            BuiltinPreviewBody::Image { image } => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(metrics::SPACE_LG))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(
                    img(image.clone())
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(metrics::CONTROL_RADIUS)),
                )
                .into_any_element(),
            BuiltinPreviewBody::Text {
                text,
                truncated,
                monospace,
            } => self.render_text_preview_body(text, *truncated, *monospace, scale),
            BuiltinPreviewBody::Directory { entries, truncated } => {
                self.render_directory_preview_body(entries, *truncated, scale)
            }
            BuiltinPreviewBody::Files { items } => self.render_files_preview_body(items, scale),
            BuiltinPreviewBody::Metadata { extension, size } => {
                Self::render_metadata_preview_body(item, extension.as_deref(), *size, scale)
            }
        }
    }

    fn render_text_preview_body(
        &self,
        text: &str,
        truncated: bool,
        monospace: bool,
        scale: f32,
    ) -> AnyElement {
        let mut text_block = div()
            .w_full()
            .text_size(px(metrics::CAPTION_SIZE * scale))
            .line_height(px(metrics::CAPTION_SIZE
                * metrics::CAPTION_LINE_HEIGHT
                * scale))
            .text_color(theme::primary());
        if monospace {
            text_block = text_block.font_family(crate::platform::mono_font_family());
        }
        div()
            .id("builtin-preview-scroll")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .track_scroll(&self.preview.scroll)
            .overflow_y_scroll()
            .px(px(metrics::SPACE_XL))
            .py(px(metrics::SPACE_MD))
            .child(text_block.child(text.to_owned()))
            .when(truncated, |el| {
                el.child(
                    div()
                        .pt(px(metrics::SPACE_SM))
                        .caption_text_scaled(scale)
                        .text_color(theme::muted())
                        .child("… (256 KB)"),
                )
            })
            .vertical_scrollbar(&self.preview.scroll)
            .into_any_element()
    }

    fn render_directory_preview_body(
        &self,
        entries: &[DirectoryPreviewEntry],
        truncated: bool,
        scale: f32,
    ) -> AnyElement {
        div()
            .id("builtin-preview-scroll")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .track_scroll(&self.preview.scroll)
            .overflow_y_scroll()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_XS))
            .children(entries.iter().map(|entry| {
                div()
                    .w_full()
                    .px(px(metrics::SPACE_SM))
                    .py(px(metrics::SPACE_XS))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .child(
                        Icon::new(if entry.is_dir {
                            IconName::Folder
                        } else {
                            IconName::File
                        })
                        .size(px(metrics::ICON_SIZE * scale))
                        .text_color(if entry.is_dir {
                            theme::accent()
                        } else {
                            theme::secondary()
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .caption_text_scaled(scale)
                            .text_color(theme::primary())
                            .child(entry.name.clone()),
                    )
                    .when_some(entry.size, |row, size| {
                        row.child(
                            div()
                                .flex_none()
                                .caption_text_scaled(scale)
                                .text_color(theme::muted())
                                .child(format_byte_size(size)),
                        )
                    })
            }))
            .when(truncated, |el| {
                el.child(
                    div()
                        .px(px(metrics::SPACE_SM))
                        .py(px(metrics::SPACE_XS))
                        .caption_text_scaled(scale)
                        .text_color(theme::muted())
                        .child("…"),
                )
            })
            .vertical_scrollbar(&self.preview.scroll)
            .into_any_element()
    }

    fn render_files_preview_body(&self, items: &[FilePreviewSummary], scale: f32) -> AnyElement {
        div()
            .id("builtin-preview-scroll")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .track_scroll(&self.preview.scroll)
            .overflow_y_scroll()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_XS))
            .children(items.iter().map(|entry| {
                div()
                    .w_full()
                    .px(px(metrics::SPACE_SM))
                    .py(px(metrics::SPACE_XS))
                    .rounded(px(metrics::CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .child(
                        Icon::new(if entry.is_dir {
                            IconName::Folder
                        } else {
                            IconName::File
                        })
                        .size(px(metrics::ICON_SIZE * scale))
                        .text_color(theme::secondary()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .caption_text_scaled(scale)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::primary())
                                    .child(entry.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .caption_text_scaled(scale)
                                    .text_color(theme::muted())
                                    .child(entry.path.clone()),
                            ),
                    )
                    .when_some(entry.size, |row, size| {
                        row.child(
                            div()
                                .flex_none()
                                .caption_text_scaled(scale)
                                .text_color(theme::muted())
                                .child(format_byte_size(size)),
                        )
                    })
            }))
            .vertical_scrollbar(&self.preview.scroll)
            .into_any_element()
    }

    fn render_metadata_preview_body(
        item: &BuiltinPreview,
        extension: Option<&str>,
        size: Option<u64>,
        scale: f32,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(metrics::SPACE_XXL))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(metrics::SPACE_SM))
            .child(
                Icon::new(IconName::File)
                    .size(px(metrics::ROW_ICON_SLOT))
                    .text_color(theme::muted()),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .body_text_scaled(scale)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(item.title.clone()),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .caption_text_scaled(scale)
                    .text_color(theme::muted())
                    .child(item.subtitle.clone()),
            )
            .when(extension.is_some() || size.is_some(), |el| {
                let summary = [
                    extension.map(str::to_ascii_uppercase),
                    size.map(format_byte_size),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                el.child(
                    div()
                        .caption_text_scaled(scale)
                        .text_color(theme::secondary())
                        .child(summary),
                )
            })
            .into_any_element()
    }

    fn render_preview_footer(
        &self,
        preview: Option<&BuiltinPreview>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copyable = preview
            .and_then(BuiltinPreview::copyable_text)
            .map(str::to_owned);
        let can_open_file = matches!(self.screen, Screen::Launcher | Screen::FileSearch)
            && self.can_preview_selected_file();
        div()
            .flex_none()
            .px(px(metrics::SPACE_XL))
            .py(px(metrics::SPACE_SM))
            .border_t(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .bg(theme::control_surface().opacity(0.4))
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_SM))
                    .child(components::keycap_scaled("Space", scale))
                    .child(components::keycap_scaled("Esc", scale))
                    .child(
                        div()
                            .caption_text_scaled(scale)
                            .text_color(theme::muted())
                            .child(l10n::close(self.locale)),
                    ),
            )
            .when_some(copyable, |bar, text| {
                bar.child(
                    Button::new("builtin-preview-copy")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Copy)
                        .label(l10n::copy(self.locale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_text_with_feedback(text.clone(), cx);
                        })),
                )
            })
            .when(can_open_file, |bar| {
                bar.child(
                    Button::new("builtin-preview-open")
                        .ghost()
                        .xsmall()
                        .icon(IconName::ExternalLink)
                        .label(l10n::open(self.locale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_preview(cx);
                            this.activate_selection(cx);
                        })),
                )
            })
            .into_any_element()
    }
}
