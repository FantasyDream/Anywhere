//! Project one selected object. Never export a graph, provider properties or raw paths.
use super::resources::SelectedResource;
use crate::core::context::{ContextValue, ResolvedContext};
use crate::features::tools::ENTRY_CONTEXT;
use anyhow::Result;
use anywhere_protocol::{
    web_plugin::{WebInput, WebInputReason, WebPermission, WebResource, WebResourceKind},
    *,
};
use std::path::PathBuf;

use anywhere_protocol::web_bridge::MAX_TEXT_BYTES;
const MAX_RESOURCES: usize = 128;
pub(super) type Resources = Option<SelectedResource>;

pub(super) fn build_with_resources(
    context: &ResolvedContext,
    permissions: &[WebPermission],
) -> Result<(WebInput, Resources)> {
    let empty = |reason| (WebInput::Empty { reason }, None);
    if context.type_id == ENTRY_CONTEXT {
        return Ok(empty(WebInputReason::NoObject));
    }
    let granted = permissions.iter().any(|permission| matches!(permission, WebPermission::ContextRead { types } if types.contains(&context.type_id)));
    if !granted {
        return Ok(empty(WebInputReason::PermissionDenied));
    }
    let source = context.source;
    let input = match (&*context.type_id, &context.value) {
        (TEXT, ContextValue::Text(text)) if text.len() <= MAX_TEXT_BYTES => WebInput::Text {
            source,
            text: text.to_string(),
        },
        (URL, ContextValue::Url(url)) if url.as_str().len() <= MAX_TEXT_BYTES => WebInput::Url {
            source,
            url: url.to_string(),
        },
        (TEXT, ContextValue::Text(_)) | (URL, ContextValue::Url(_)) => {
            return Ok(empty(WebInputReason::TooLarge))
        }
        (FILE, ContextValue::File(path)) | (DIRECTORY, ContextValue::Directory(path)) => {
            let kind = if context.type_id == FILE {
                WebResourceKind::File
            } else {
                WebResourceKind::Directory
            };
            let file_search_handle =
                source == ContextSource::UserInput && context.provider_id == "file-search";
            let identity = (kind == WebResourceKind::File
                && (source == ContextSource::FinderSelection || file_search_handle)
                && context.depth == 0
                && context.source_context_id.is_none())
            .then_some(context.selected_file)
            .flatten();
            let read = identity.is_some() && permissions.contains(&WebPermission::ResourcesRead {});
            let preview =
                identity.is_some() && permissions.contains(&WebPermission::PreviewOpen {});
            let (mut input, _) = resources(source, [(path, kind)])?;
            let WebInput::Resources { items, .. } = &mut input else {
                return Ok((input, None));
            };
            let Some(item) = items.first_mut() else {
                return Ok((input, None));
            };
            item.readable = read;
            item.previewable = preview;
            let lease = identity
                .filter(|_| read || preview)
                .map(|identity| SelectedResource {
                    handle: item.handle.clone(),
                    name: item.name.clone(),
                    path: path.clone(),
                    identity,
                    access: Default::default(),
                });
            return Ok((input, lease));
        }
        (FILE_SELECTION, ContextValue::FileSelection(paths)) => {
            if paths.len() > MAX_RESOURCES {
                return Ok(empty(WebInputReason::TooLarge));
            }
            // Metadata is deliberately not stat'ed here. Selection items may be files or
            // directories; unknown is accurate until a separately authorized Host operation.
            return resources(source, paths.iter().map(|p| (p, WebResourceKind::Unknown)));
        }
        (kind, ContextValue::Extension(text))
            if kind.starts_with("plugin.") && text.len() <= MAX_TEXT_BYTES =>
        {
            WebInput::Data {
                type_id: kind.into(),
                value: serde_json::from_str(text)?,
            }
        }
        _ => return Ok(empty(WebInputReason::UnsupportedType)),
    };
    Ok((input, None))
}

fn resources<'a>(
    source: ContextSource,
    paths: impl IntoIterator<Item = (&'a PathBuf, WebResourceKind)>,
) -> Result<(WebInput, Resources)> {
    let mut items = vec![];
    for (path, kind) in paths {
        let handle = super::token()?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Selected item".into());
        if name.len() > 1024 {
            return Ok((
                WebInput::Empty {
                    reason: WebInputReason::TooLarge,
                },
                None,
            ));
        }
        items.push(WebResource {
            handle,
            name,
            kind,
            readable: false,
            previewable: false,
        });
    }
    Ok((WebInput::Resources { source, items }, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::filesystem::search::{authorize_single_file, FileSearchPolicy};
    use anywhere_platform::{selected_file::SelectedFileIdentity, FileSearchOptions};
    use anywhere_protocol::{DIRECTORY, FILE};

    #[test]
    fn file_search_handle_authorization_rejects_links_hidden_excluded_and_out_of_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let regular = root.join("notes.md");
        std::fs::write(&regular, "# notes\n").unwrap();
        let hidden = root.join(".secret.md");
        std::fs::write(&hidden, "hidden").unwrap();
        let ignored_dir = root.join("node_modules");
        std::fs::create_dir(&ignored_dir).unwrap();
        let in_ignored = ignored_dir.join("mod.js");
        std::fs::write(&in_ignored, "export {};\n").unwrap();
        let outside = temp.path().parent().unwrap();
        let outside_file = root.join("subdir");
        std::fs::create_dir(&outside_file).unwrap();
        let linked = root.join("alias.md");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&regular, &linked).unwrap();

        let policy = FileSearchPolicy {
            enabled: true,
            home_files: false,
            generation: 1,
            options: FileSearchOptions {
                roots: vec![root.clone()],
                excluded_directory_names: vec!["node_modules".into()],
                include_hidden: false,
                ..Default::default()
            },
        };

        let make_ctx =
            |path: PathBuf, provider: &str, source: ContextSource, type_id: &str, depth: u8| {
                let value = if type_id == DIRECTORY {
                    ContextValue::Directory(path)
                } else {
                    ContextValue::File(path)
                };
                let mut ctx = ResolvedContext::new(type_id, value, source, provider);
                ctx.depth = depth;
                ctx
            };

        // Disabled policy rejects regular in-root file.
        let disabled = FileSearchPolicy {
            enabled: false,
            ..policy.clone()
        };
        assert!(authorize_single_file(
            &make_ctx(
                regular.clone(),
                "file-search",
                ContextSource::UserInput,
                FILE,
                0
            ),
            &disabled,
        )
        .is_none());

        // Authorized link provider, symlink path, wrong source, directory, hidden, excluded, depth > 0, out-of-root all return None.
        assert!(authorize_single_file(
            &make_ctx(
                regular.clone(),
                "file-search-link:0123456789abcdef",
                ContextSource::UserInput,
                FILE,
                0
            ),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(
                linked.clone(),
                "file-search",
                ContextSource::UserInput,
                FILE,
                0
            ),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(
                regular.clone(),
                "file-search",
                ContextSource::Clipboard,
                FILE,
                0
            ),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(
                outside_file,
                "file-search",
                ContextSource::UserInput,
                DIRECTORY,
                0
            ),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(hidden, "file-search", ContextSource::UserInput, FILE, 0),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(in_ignored, "file-search", ContextSource::UserInput, FILE, 0),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(
                regular.clone(),
                "file-search",
                ContextSource::UserInput,
                FILE,
                1
            ),
            &policy
        )
        .is_none());
        assert!(authorize_single_file(
            &make_ctx(
                outside.join("outside.txt"),
                "file-search",
                ContextSource::UserInput,
                FILE,
                0
            ),
            &policy
        )
        .is_none());

        // Identity projection respects depth, provider and captured SelectedFileIdentity.
        let perms = vec![
            WebPermission::ContextRead {
                types: vec![FILE.into()],
            },
            WebPermission::ResourcesRead {},
            WebPermission::PreviewOpen {},
        ];
        let mut link_ctx = make_ctx(
            regular.clone(),
            "file-search-link:0123456789abcdef",
            ContextSource::UserInput,
            FILE,
            0,
        );
        let captured = SelectedFileIdentity::capture(&regular).ok();
        link_ctx.selected_file = captured;
        let (link_input, _) = build_with_resources(&link_ctx, &perms).unwrap();
        let WebInput::Resources { items, .. } = link_input else {
            panic!("expected resources input");
        };
        assert!(!items[0].readable && !items[0].previewable);

        let mut search_ctx = make_ctx(regular, "file-search", ContextSource::UserInput, FILE, 0);
        search_ctx.selected_file = None;
        let (no_id_input, _) = build_with_resources(&search_ctx, &perms).unwrap();
        let WebInput::Resources { items, .. } = no_id_input else {
            panic!("expected resources input");
        };
        assert!(!items[0].readable && !items[0].previewable);

        if let Some(identity) = captured {
            search_ctx.selected_file = Some(identity);
            let (ok_input, _) = build_with_resources(&search_ctx, &perms).unwrap();
            let WebInput::Resources { source, items } = ok_input else {
                panic!("expected resources input");
            };
            assert_eq!(source, ContextSource::UserInput);
            assert!(items[0].readable && items[0].previewable);
        }
    }
}
