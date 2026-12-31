//! Convert native UTF-16 selections and highlight ranges to GPUI byte ranges.

use anywhere_protocol::native_bridge::{
    NativeHighlightSpan, NativeSelection, NativeSelectionDirection, NativeTokenKind,
    MAX_HIGHLIGHT_SPANS, MAX_HIGHLIGHT_UTF16,
};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub range: Range<usize>,
    pub kind: NativeTokenKind,
}

pub fn utf16_to_utf8(text: &str, offset: usize) -> Option<usize> {
    let mut utf16 = 0usize;
    for (byte, character) in text.char_indices() {
        if utf16 == offset {
            return Some(byte);
        }
        utf16 = utf16.checked_add(character.len_utf16())?;
        if utf16 > offset {
            return None;
        }
    }
    (utf16 == offset).then_some(text.len())
}

pub fn utf8_to_utf16(text: &str, offset: usize) -> Option<usize> {
    if offset > text.len() || !text.is_char_boundary(offset) {
        return None;
    }
    Some(text[..offset].encode_utf16().count())
}

pub fn selection_to_bytes(text: &str, selection: &NativeSelection) -> Option<(Range<usize>, bool)> {
    selection.validate().ok()?;
    let start = utf16_to_utf8(text, selection.start as usize)?;
    let end = utf16_to_utf8(text, selection.end as usize)?;
    (start <= end).then(|| {
        (
            start..end,
            selection.direction == NativeSelectionDirection::Backward,
        )
    })
}

pub fn selection_to_native(
    text: &str,
    range: Range<usize>,
    reversed: bool,
) -> Option<NativeSelection> {
    let start = utf8_to_utf16(text, range.start)?;
    let end = utf8_to_utf16(text, range.end)?;
    if start > end {
        return None;
    }
    Some(NativeSelection {
        start: u32::try_from(start).ok()?,
        end: u32::try_from(end).ok()?,
        direction: if start == end {
            NativeSelectionDirection::None
        } else if reversed {
            NativeSelectionDirection::Backward
        } else {
            NativeSelectionDirection::Forward
        },
    })
}

/// Return no decorations when the document exceeds the native highlight budget.
/// The text itself is never changed or truncated by a highlight downgrade.
pub fn decorations(text: &str, spans: &[NativeHighlightSpan]) -> Vec<Decoration> {
    if spans.len() > MAX_HIGHLIGHT_SPANS {
        return Vec::new();
    }

    let mut boundaries = Vec::with_capacity(spans.len() * 2);
    let mut previous_end = 0u32;
    for span in spans {
        if span.validate().is_err() || span.start < previous_end {
            return Vec::new();
        }
        boundaries.push(span.start);
        boundaries.push(span.end);
        previous_end = span.end;
    }

    let mut offsets = Vec::with_capacity(boundaries.len());
    let mut boundary_index = 0usize;
    let mut utf16 = 0usize;
    for (byte, character) in text.char_indices() {
        while boundary_index < boundaries.len() && boundaries[boundary_index] as usize == utf16 {
            offsets.push(byte);
            boundary_index += 1;
        }
        let Some(next) = utf16.checked_add(character.len_utf16()) else {
            return Vec::new();
        };
        if next > MAX_HIGHLIGHT_UTF16 {
            return Vec::new();
        }
        utf16 = next;
    }
    while boundary_index < boundaries.len() && boundaries[boundary_index] as usize == utf16 {
        offsets.push(text.len());
        boundary_index += 1;
    }
    if boundary_index != boundaries.len() {
        return Vec::new();
    }

    let mut result = Vec::with_capacity(spans.len());
    for (index, span) in spans.iter().enumerate() {
        let start = offsets[index * 2];
        let end = offsets[index * 2 + 1];
        if start < end {
            result.push(Decoration {
                range: start..end,
                kind: span.kind,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(start: u32, end: u32, direction: NativeSelectionDirection) -> NativeSelection {
        NativeSelection {
            start,
            end,
            direction,
        }
    }

    fn span(start: u32, end: u32, kind: NativeTokenKind) -> NativeHighlightSpan {
        NativeHighlightSpan { start, end, kind }
    }

    #[test]
    fn converts_surrogate_pairs_without_splitting_a_character() {
        let text = "a中😀b";
        assert_eq!(utf16_to_utf8(text, 0), Some(0));
        assert_eq!(utf16_to_utf8(text, 1), Some(1));
        assert_eq!(utf16_to_utf8(text, 2), Some(4));
        assert_eq!(utf16_to_utf8(text, 3), None);
        assert_eq!(utf16_to_utf8(text, 4), Some(8));
        assert_eq!(utf16_to_utf8(text, 5), Some(9));
        assert_eq!(utf16_to_utf8(text, 6), None);
        for (byte, unit) in [(0, 0), (1, 1), (4, 2), (8, 4), (9, 5)] {
            assert_eq!(utf8_to_utf16(text, byte), Some(unit));
            assert_eq!(utf16_to_utf8(text, unit), Some(byte));
        }
    }

    #[test]
    fn preserves_reversed_selection_and_rejects_invalid_boundaries() {
        let text = "x😀y";
        let mapped =
            selection_to_bytes(text, &selection(1, 3, NativeSelectionDirection::Backward)).unwrap();
        assert_eq!(mapped, (1..5, true));
        assert_eq!(
            selection_to_native(text, mapped.0, mapped.1),
            Some(selection(1, 3, NativeSelectionDirection::Backward))
        );
        assert!(
            selection_to_bytes(text, &selection(2, 3, NativeSelectionDirection::Forward)).is_none()
        );
        assert!(
            selection_to_bytes(text, &selection(0, 8, NativeSelectionDirection::Forward)).is_none()
        );
    }

    #[test]
    fn maps_highlight_spans_and_downgrades_without_losing_text() {
        let text = "\"中文\"😀";
        let spans = [
            span(0, 4, NativeTokenKind::String),
            span(4, 6, NativeTokenKind::Boolean),
        ];
        assert_eq!(
            decorations(text, &spans),
            vec![
                Decoration {
                    range: 0..8,
                    kind: NativeTokenKind::String
                },
                Decoration {
                    range: 8..12,
                    kind: NativeTokenKind::Boolean
                }
            ]
        );
        let overlap = [spans[0].clone(), span(3, 4, NativeTokenKind::Key)];
        assert!(decorations(text, &overlap).is_empty());
        let large = "x".repeat(MAX_HIGHLIGHT_UTF16 + 1);
        assert!(decorations(&large, &[]).is_empty());
        let large_span = [span(0, 1, NativeTokenKind::String)];
        assert!(decorations(&large, &large_span).is_empty());
    }

    #[test]
    fn maps_ordered_spans_across_crlf_cjk_emoji_and_empty_ranges() {
        let text = "{\r\n  \"名\": \"😀\",\r\n  \"n\": 12\r\n}";
        let key = text.find("\"名\"").unwrap();
        let emoji = text.find('😀').unwrap();
        let number = text.find("12").unwrap();
        let ranges = [
            (0, 0, NativeTokenKind::Null),
            (key, key + "\"名\"".len(), NativeTokenKind::Key),
            (emoji, emoji + '😀'.len_utf8(), NativeTokenKind::String),
            (number, number + 2, NativeTokenKind::Number),
        ];
        let spans = ranges
            .iter()
            .map(|&(start, end, kind)| NativeHighlightSpan {
                start: utf8_to_utf16(text, start).unwrap() as u32,
                end: utf8_to_utf16(text, end).unwrap() as u32,
                kind,
            })
            .collect::<Vec<_>>();
        let expected = ranges
            .iter()
            .filter(|&&(start, end, _)| start < end)
            .map(|&(start, end, kind)| Decoration {
                range: start..end,
                kind,
            })
            .collect::<Vec<_>>();
        assert_eq!(decorations(text, &spans), expected);

        let trailing = [
            NativeHighlightSpan {
                start: 0,
                end: utf8_to_utf16(text, text.len()).unwrap() as u32,
                kind: NativeTokenKind::String,
            },
            NativeHighlightSpan {
                start: utf8_to_utf16(text, text.len()).unwrap() as u32,
                end: utf8_to_utf16(text, text.len()).unwrap() as u32,
                kind: NativeTokenKind::Null,
            },
        ];
        assert_eq!(
            decorations(text, &trailing),
            vec![Decoration {
                range: 0..text.len(),
                kind: NativeTokenKind::String,
            }]
        );
    }

    #[test]
    fn rejects_surrogate_interior_and_out_of_range_boundaries() {
        let text = "\"😀\"";
        let invalid = [
            span(2, 3, NativeTokenKind::String),
            span(1, 2, NativeTokenKind::String),
            span(4, 5, NativeTokenKind::String),
        ];
        for span in invalid {
            assert!(decorations(text, &[span]).is_empty());
        }
        assert!(
            decorations(text, &[span(1, 3, NativeTokenKind::String)]).eq(&[Decoration {
                range: 1..5,
                kind: NativeTokenKind::String,
            }])
        );
    }

    #[test]
    fn maps_the_maximum_number_of_spans_without_quadratic_work() {
        let text = "a".repeat(MAX_HIGHLIGHT_SPANS);
        let spans = (0..MAX_HIGHLIGHT_SPANS)
            .map(|index| span(index as u32, index as u32 + 1, NativeTokenKind::String))
            .collect::<Vec<_>>();
        let mapped = decorations(&text, &spans);
        assert_eq!(mapped.len(), MAX_HIGHLIGHT_SPANS);
        assert_eq!(mapped[0].range, 0..1);
        assert_eq!(
            mapped[MAX_HIGHLIGHT_SPANS - 1].range,
            MAX_HIGHLIGHT_SPANS - 1..MAX_HIGHLIGHT_SPANS
        );

        let too_many = (0..=MAX_HIGHLIGHT_SPANS)
            .map(|index| span(index as u32, index as u32 + 1, NativeTokenKind::String))
            .collect::<Vec<_>>();
        assert!(decorations(&"a".repeat(MAX_HIGHLIGHT_SPANS + 1), &too_many).is_empty());
    }
}
