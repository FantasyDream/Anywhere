"""Guard alpha preservation and invalid token values across GPUI and Web."""
import copy
import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    'design_tokens',
    Path(__file__).resolve().parents[1] / 'generate-design-tokens.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

ROOT = Path(__file__).resolve().parents[2]


def _parse_argb(value):
    raw = int(value[1:], 16)
    return (((raw >> 24) & 255) / 255.0, ((raw >> 16) & 255) / 255.0,
            ((raw >> 8) & 255) / 255.0, (raw & 255) / 255.0)


def _blend(fg, bg):
    alpha, r, g, b = fg
    _, br, bg_c, bb = bg
    return (1.0, alpha * r + (1.0 - alpha) * br,
            alpha * g + (1.0 - alpha) * bg_c, alpha * b + (1.0 - alpha) * bb)


def _luminance(color):
    _, r, g, b = color

    def channel(value):
        return value / 12.92 if value <= 0.03928 else ((value + 0.055) /
                                                       1.055)**2.4

    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def _contrast_ratio(first, second):
    light, dark = sorted([_luminance(first), _luminance(second)], reverse=True)
    return (light + 0.05) / (dark + 0.05)


class DesignTokenTests(unittest.TestCase):

    def test_product_and_sdk_use_the_same_system_fonts(self):
        spec = json.loads((ROOT / 'resources/design-tokens.json').read_text())
        css, rust = module.render(spec)
        self.assertIn('pub const FONT_UI: &str = ".SystemUIFont";', rust)
        sdk = (ROOT / 'plugins/plugin-sdk/styles/fonts.css').read_text()
        for stack in spec['fonts'].values():
            self.assertIn(stack, css)
            self.assertIn(stack, sdk)
        self.assertFalse(list((ROOT / 'resources/fonts').glob('*.ttf')))

    def test_argb_becomes_css_rgba_without_losing_transparency(self):
        self.assertEqual(module.css_color('#a0303438'), '#303438a0')
        self.assertEqual(module.css_color('#00123456'), '#12345600')
        self.assertEqual(module.css_color('#FFabcdef'), '#abcdefff')

    def test_ambiguous_color_forms_are_rejected(self):
        for value in ['#123456', '#fff', 'rgba(1,2,3,4)', '#zz123456', 12]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                module.css_color(value)

    def valid(self):
        return {
            'schemaVersion': 3,
            'colorFormat': 'ARGB',
            'palettes': {
                'opaqueDark': {
                    'primary': '#fff7f8fa'
                },
                'glassDark': {
                    'extends': 'opaqueDark',
                    'primary': '#ffffffff'
                },
                'glassLight': {
                    'extends': 'opaqueDark',
                    'primary': '#ff101010'
                }
            },
            'contrast': {
                'opaqueDark': {
                    'primary': '#ffffffff'
                },
                'glassDark': {},
                'glassLight': {
                    'primary': '#ff000000'
                },
                'fixed': {}
            },
            'desktop': {
                'light': {
                    'window': '#fff6f6f6',
                    'primary': '#ff202022',
                    'selectionFill': '#ff0069dc',
                    'selectionInk': '#ffffffff'
                },
                'dark': {
                    'window': '#ff242424',
                    'primary': '#fff6f6f7',
                    'selectionFill': '#ff0962c8',
                    'selectionInk': '#ffffffff'
                }
            },
            'fixed': {
                'menuSurface': '#ff2b2e35'
            },
            'metrics': {
                'radius': {
                    'value': 8,
                    'unit': 'px'
                },
                'headingWeight': {
                    'value': 600,
                    'unit': 'fontWeight'
                }
            },
            'fonts': {
                'fontUi': 'system-ui'
            },
            'aliases': {
                'text': 'primary'
            }
        }

    def test_font_weights_have_matching_gpui_and_css_types(self):
        css, rust = module.render(self.valid())
        self.assertIn(':root { color-scheme: dark; }', css)
        self.assertIn('--aw-primary: #f7f8faff;', css)
        self.assertIn('--aw-menu-surface: #2b2e35ff;', css)
        self.assertIn('--aw-heading-weight: 600;', css)
        self.assertIn('--aw-text: var(--aw-primary);', css)
        self.assertIn('pub const HEADING_WEIGHT: f32 = 600.0;', rust)
        self.assertIn('pub const TEXT: u32 = colors::OPAQUE_DARK.primary;',
                      rust)
        self.assertIn('pub fn web_variables(&self)', rust)
        self.assertIn('pub const FONT_UI: &str = ".SystemUIFont";', rust)
        self.assertIn('pub mod desktop {', rust)
        self.assertIn('pub const LIGHT: DesktopPalette = DesktopPalette {',
                      rust)
        self.assertIn('pub const DARK: DesktopPalette = DesktopPalette {', rust)
        css2, rust2 = module.render(self.valid())
        self.assertEqual((css, rust), (css2, rust2))

    def test_invalid_units_weights_and_style_injection_are_rejected(self):
        for mutate in [
                lambda s: s['metrics']['radius'].update(unit='em'),
                lambda s: s['metrics']['radius'].update(value=float('nan')),
                lambda s: s['metrics']['radius'].update(value=True),
                lambda s: s['metrics']['headingWeight'].update(value=650),
                lambda s: s['fonts'].update(fontUi='x;</style><script>'),
                lambda s: s['aliases'].update(text='missing'),
                lambda s: s['metrics'].update(primary={
                    'value': 1,
                    'unit': 'px'
                }),
                lambda s: s['palettes']['glassDark'].update(extends='glassLight'
                                                           ),
                lambda s: s['palettes']['glassLight'].update(glassLightPrimary=
                                                             '#ff000000'),
                lambda s: s['fixed'].update(primary='#ff000000'),
                lambda s: s['contrast']['opaqueDark'].update(unknown='#ff000000'
                                                            ),
                lambda s: s['metrics']['radius'].update(value=0),
                lambda s: s['metrics']['radius'].update(value=-4),
                lambda s: s['desktop']['dark'].pop('primary'),
                lambda s: s['desktop']['light'].update(primary='#123456'),
        ]:
            value = copy.deepcopy(self.valid())
            mutate(value)
            with self.assertRaises(ValueError):
                module.render(value)

    def test_repository_tokens_keep_palette_roles_and_light_contrast(self):
        spec_data = json.loads(
            (ROOT / 'resources/design-tokens.json').read_text())
        palettes = module.expand_palettes(spec_data['palettes'])
        self.assertEqual(set(palettes['opaqueDark']),
                         set(palettes['glassDark']))
        self.assertEqual(set(palettes['opaqueDark']),
                         set(palettes['glassLight']))
        self.assertFalse(set(palettes['opaqueDark']) & set(spec_data['fixed']))

        for palette in palettes.values():
            for role in ['window', 'sidebar', 'card', 'resultSurface']:
                self.assertEqual(_parse_argb(palette[role])[0], 0, role)
        for palette in spec_data['contrast'].values():
            self.assertNotIn('window', palette)
        light = palettes['glassLight']
        # Windows composition bounds the neutral material at this reference
        # brightness. Desktop sampling on AppKit needs physical acceptance.
        win = _parse_argb('#ffc0c0c0')
        for role in [
                'primary', 'secondary', 'muted', 'accent', 'warning', 'danger',
                'success'
        ]:
            fg = _parse_argb(light[role])
            self.assertGreaterEqual(_contrast_ratio(fg, win), 4.5, role)
        for role in [
                'iconBlue', 'iconGreen', 'iconCoral', 'iconPurple', 'iconAmber',
                'iconPink', 'iconNeutral'
        ]:
            fg = _parse_argb(light[role])
            self.assertGreaterEqual(_contrast_ratio(fg, win), 3.0, role)

    def test_selected_ink_and_marker_contrast_across_palettes(self):
        spec = json.loads((ROOT / 'resources/design-tokens.json').read_text())
        palettes = module.expand_palettes(spec['palettes'])
        for name, palette in palettes.items():
            backdrops = (['#ffa0a0a0', '#fff6f6f6', '#ffffffff']
                         if name == 'glassLight' else
                         ['#ff1e1e1e', '#ff373737', '#ff6f6f6f'])
            marker = _parse_argb(palette['resultSelectedIndicator'])
            for role in ['resultSurfaceSelected', 'resultSelectedHover']:
                tint = _parse_argb(palette[role])
                self.assertGreater(tint[0], 0, (name, role))
                self.assertLess(tint[0], 1, (name, role))
                self.assertEqual(tint[1], tint[2], (name, role))
                self.assertEqual(tint[2], tint[3], (name, role))
                for raw_base in backdrops:
                    base = _parse_argb(raw_base)
                    surface = _blend(tint, base)
                    for foreground in [
                            'resultSelectedPrimary', 'resultSelectedSecondary'
                    ]:
                        self.assertGreaterEqual(
                            _contrast_ratio(_parse_argb(palette[foreground]),
                                            surface), 4.5,
                            (name, role, foreground))
                    self.assertGreaterEqual(_contrast_ratio(marker, surface),
                                            3.0, (name, role))
                    self.assertGreaterEqual(_contrast_ratio(marker, base), 3.0,
                                            name)
            self.assertGreaterEqual(
                _contrast_ratio(_parse_argb(palette['commitInk']),
                                _parse_argb(palette['commitSurface'])), 4.5,
                name)

    def test_action_menu_and_editor_text_contrast(self):
        spec_data = json.loads(
            (ROOT / 'resources/design-tokens.json').read_text())
        palettes = module.expand_palettes(spec_data['palettes'])
        for name, palette in palettes.items():
            for role in ['actionMenuSurface', 'actionMenuSelection']:
                surface = _parse_argb(palette[role])
                self.assertEqual(surface[0], 1.0, (name, role))
                ink = (palette['actionMenuSelectionInk']
                       if role == 'actionMenuSelection' else palette['primary'])
                self.assertGreaterEqual(
                    _contrast_ratio(_parse_argb(ink), surface), 4.5,
                    (name, role))

        for name, palette in palettes.items():
            is_light = name == 'glassLight'
            backdrops = (['#ff888888', '#fff6f6f6']
                         if is_light else ['#ff1e1e1e', '#ff6f6f6f'])
            tint = _parse_argb(palette['editorSurface'])
            self.assertLess(tint[0], 1.0)
            for raw_base in backdrops:
                editor = _blend(tint, _parse_argb(raw_base))
                for role in [
                        'primary', 'iconBlue', 'iconGreen', 'iconAmber',
                        'iconPurple'
                ]:
                    self.assertGreaterEqual(
                        _contrast_ratio(_parse_argb(palette[role]), editor),
                        4.5, (name, role, raw_base))

    def test_desktop_light_and_dark_roles_match_and_meet_contrast(self):
        spec_data = json.loads(
            (ROOT / 'resources/design-tokens.json').read_text())
        desktop, roles = module.expand_desktop(spec_data['desktop'])
        self.assertEqual(set(desktop['light']), set(desktop['dark']))
        self.assertIn('selectionFill', roles)
        for mode_name, palette in desktop.items():
            for role, color in palette.items():
                _, red, green, blue = _parse_argb(color)
                self.assertEqual(red, green, (mode_name, role))
                self.assertEqual(green, blue, (mode_name, role))
            tint = _parse_argb(palette['windowTint'])
            self.assertGreater(tint[0], 0.0, (mode_name, 'windowTint'))
            self.assertLess(tint[0], 1.0, (mode_name, 'windowTint'))
            backdrops = ('#ff000000', '#ffffffff', '#ffff0000', '#ff0066ff')
            for raw_backdrop in backdrops:
                composited = _blend(tint, _parse_argb(raw_backdrop))
                for ink_role in ('primary', 'secondary', 'muted', 'placeholder',
                                 'accent', 'warning', 'danger', 'success'):
                    self.assertGreaterEqual(
                        _contrast_ratio(_parse_argb(palette[ink_role]),
                                        composited),
                        4.5,
                        (mode_name, 'windowTint', raw_backdrop, ink_role),
                    )
                hovered = _blend(_parse_argb(palette['hover']), composited)
                self.assertGreaterEqual(
                    _contrast_ratio(_parse_argb(palette['primary']), hovered),
                    4.5,
                    (mode_name, 'hover', raw_backdrop),
                )
                selected = _blend(_parse_argb(palette['selectionFill']),
                                  composited)
                self.assertGreaterEqual(
                    _contrast_ratio(_parse_argb(palette['selectionInk']),
                                    selected),
                    4.5,
                    (mode_name, 'selectionFill', raw_backdrop),
                )
                for ink_role, background in [('selectionSecondary', selected),
                                             ('muted', hovered),
                                             ('placeholder', hovered)]:
                    self.assertGreaterEqual(
                        _contrast_ratio(_parse_argb(palette[ink_role]),
                                        background), 4.5,
                        (mode_name, raw_backdrop, ink_role))
                self.assertGreaterEqual(
                    _contrast_ratio(_parse_argb(palette['focusRing']),
                                    composited),
                    3.0,
                    (mode_name, 'focusRing', raw_backdrop),
                )
            for surface_role in ('window', 'surface', 'elevated', 'field'):
                bg = _parse_argb(palette[surface_role])
                self.assertEqual(bg[0], 1.0, (mode_name, surface_role))
                for ink_role in ('primary', 'secondary', 'muted', 'accent',
                                 'warning', 'danger', 'success'):
                    self.assertGreaterEqual(
                        _contrast_ratio(_parse_argb(palette[ink_role]), bg),
                        4.5,
                        (mode_name, surface_role, ink_role),
                    )
            self.assertGreaterEqual(
                _contrast_ratio(
                    _parse_argb(palette['accentInk']),
                    _parse_argb(palette['accentFill']),
                ),
                4.5,
                mode_name,
            )


if __name__ == '__main__':
    unittest.main()
