use crate::ui::{
    design_tokens::{fonts, metrics},
    theme,
};
use anywhere_protocol::native_bridge::{
    NativeBlock, NativeCalloutTone, NativeKeyValueItem, NativeMetricItem,
};
use gpui_kit::{
    div, px, AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt,
};

pub(super) fn render_blocks(blocks: &[NativeBlock]) -> AnyElement {
    let mut stack = div()
        .id("plugin-workspace-blocks")
        .flex()
        .flex_col()
        .gap(px(metrics::SPACE_MD))
        .px(px(metrics::SPACE_MD))
        .py(px(metrics::SPACE_SM))
        .overflow_y_scroll();
    for (index, block) in blocks.iter().enumerate() {
        stack = stack.child(render_block(index, block));
    }
    stack.test_support().into_any_element()
}

fn render_block(index: usize, block: &NativeBlock) -> AnyElement {
    match block {
        NativeBlock::Metrics { title, items } => render_metrics(index, title.as_deref(), items),
        NativeBlock::KeyValue { title, items } => render_key_value(index, title.as_deref(), items),
        NativeBlock::Table {
            title,
            columns,
            rows,
        } => render_table(index, title.as_deref(), columns, rows),
        NativeBlock::Callout {
            tone,
            title,
            message,
        } => render_callout(index, *tone, title.as_deref(), message),
        NativeBlock::Badges { title, items } => render_badges(index, title.as_deref(), items),
        NativeBlock::Text {
            title,
            content,
            monospace,
        } => render_text(index, title.as_deref(), content, *monospace),
    }
}

fn block_title(title: &str) -> AnyElement {
    div()
        .text_size(px(metrics::CONTROL_FONT_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::secondary())
        .child(title.to_owned())
        .into_any_element()
}

fn card_container(id: String) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(metrics::SPACE_SM))
        .p(px(metrics::SPACE_MD))
        .rounded(px(metrics::CONTROL_RADIUS))
        .border(px(metrics::CONTROL_BORDER_WIDTH))
        .border_color(theme::control_border())
        .bg(theme::control_surface())
}

fn render_metrics(index: usize, title: Option<&str>, items: &[NativeMetricItem]) -> AnyElement {
    let mut container = div()
        .id(format!("plugin-block-metrics-{index}"))
        .flex()
        .flex_col()
        .gap(px(metrics::SPACE_XS));
    if let Some(title) = title {
        container = container.child(block_title(title));
    }
    let mut grid = div().flex().flex_wrap().gap(px(metrics::SPACE_SM));
    for (item_index, item) in items.iter().enumerate() {
        let mut card = card_container(format!("plugin-metric-{index}-{item_index}"))
            .flex_1()
            .min_w(px(metrics::SPACE_XXL * 5.0))
            .child(
                div()
                    .text_size(px(metrics::CONTROL_FONT_SIZE))
                    .text_color(theme::muted())
                    .child(item.label.clone()),
            )
            .child(
                div()
                    .text_size(px(metrics::SPACE_LG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(item.value.clone()),
            );
        if let Some(detail) = &item.detail {
            card = card.child(
                div()
                    .text_size(px(metrics::CONTROL_FONT_SIZE))
                    .text_color(theme::secondary())
                    .child(detail.clone()),
            );
        }
        grid = grid.child(card);
    }
    container.child(grid).test_support().into_any_element()
}

fn render_key_value(index: usize, title: Option<&str>, items: &[NativeKeyValueItem]) -> AnyElement {
    let mut card = card_container(format!("plugin-block-kv-{index}"));
    if let Some(title) = title {
        card = card.child(block_title(title));
    }
    for item in items {
        card = card.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(metrics::SPACE_MD))
                .text_size(px(metrics::CONTROL_FONT_SIZE))
                .child(div().text_color(theme::muted()).child(item.label.clone()))
                .child(
                    div()
                        .text_color(theme::primary())
                        .font_weight(FontWeight::MEDIUM)
                        .child(item.value.clone()),
                ),
        );
    }
    card.test_support().into_any_element()
}

fn render_table(
    index: usize,
    title: Option<&str>,
    columns: &[String],
    rows: &[Vec<String>],
) -> AnyElement {
    let mut card = card_container(format!("plugin-block-table-{index}"));
    if let Some(title) = title {
        card = card.child(block_title(title));
    }
    let mut header = div()
        .flex()
        .flex_row()
        .gap(px(metrics::SPACE_SM))
        .pb(px(metrics::SPACE_XS))
        .border_b(px(metrics::DIVIDER_WIDTH))
        .border_color(theme::divider());
    for column in columns {
        header = header.child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(metrics::CONTROL_FONT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::secondary())
                .child(column.clone()),
        );
    }
    card = card.child(header);
    for row in rows {
        let mut line = div().flex().flex_row().gap(px(metrics::SPACE_SM));
        for cell in row {
            line = line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(metrics::CONTROL_FONT_SIZE))
                    .text_color(theme::primary())
                    .child(cell.clone()),
            );
        }
        card = card.child(line);
    }
    card.test_support().into_any_element()
}

fn render_callout(
    index: usize,
    tone: NativeCalloutTone,
    title: Option<&str>,
    message: &str,
) -> AnyElement {
    let accent = match tone {
        NativeCalloutTone::Info => theme::accent(),
        NativeCalloutTone::Success => theme::success(),
        NativeCalloutTone::Warning => theme::warning(),
        NativeCalloutTone::Error => theme::danger(),
    };
    let mut card = card_container(format!("plugin-block-callout-{index}")).border_color(accent);
    if let Some(title) = title {
        card = card.child(
            div()
                .text_size(px(metrics::CONTROL_FONT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(title.to_owned()),
        );
    }
    card.child(
        div()
            .text_size(px(metrics::CONTROL_FONT_SIZE))
            .text_color(theme::primary())
            .child(message.to_owned()),
    )
    .test_support()
    .into_any_element()
}

fn render_badges(index: usize, title: Option<&str>, items: &[String]) -> AnyElement {
    let mut container = div()
        .id(format!("plugin-block-badges-{index}"))
        .flex()
        .flex_col()
        .gap(px(metrics::SPACE_XS));
    if let Some(title) = title {
        container = container.child(block_title(title));
    }
    let mut row = div().flex().flex_wrap().gap(px(metrics::SPACE_XS));
    for item in items {
        row = row.child(
            div()
                .px(px(metrics::CONTROL_PADDING_X))
                .py(px(metrics::CONTROL_PADDING_Y))
                .rounded(px(metrics::CONTROL_RADIUS))
                .border(px(metrics::CONTROL_BORDER_WIDTH))
                .border_color(theme::control_border())
                .bg(theme::control_surface())
                .text_size(px(metrics::CONTROL_FONT_SIZE))
                .text_color(theme::secondary())
                .child(item.clone()),
        );
    }
    container.child(row).test_support().into_any_element()
}

fn render_text(index: usize, title: Option<&str>, content: &str, monospace: bool) -> AnyElement {
    let mut card = card_container(format!("plugin-block-text-{index}"));
    if let Some(title) = title {
        card = card.child(block_title(title));
    }
    let mut body = div()
        .text_size(px(metrics::CONTROL_FONT_SIZE))
        .text_color(theme::primary())
        .child(content.to_owned());
    if monospace {
        body = body.font_family(fonts::FONT_MONO);
    }
    card.child(body).test_support().into_any_element()
}
