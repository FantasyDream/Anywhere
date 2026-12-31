// Mirror the host's list.rs limits in the standalone SDK, including UTF-8 sizes.
import {check} from './manifest.mjs';

const icons = new Set(['code', 'copy', 'file', 'globe', 'search', 'clipboard']);
const readOnly = new Set([
  'invocation.get',
  'state.get',
  'state.subscribe',
  'context.get',
  'input.get',
  'app.getSource',
  'app.getFrontmost',
  'storage.get',
  'resources.stat',
  'resources.readText',
  'text.read',
  'text.cancel',
  'request.cancel',
]);

export function listQueryMethods(methods) {
  return Object.fromEntries(
    Object.entries(methods).map(([name, policy]) => [
      name,
      readOnly.has(name) ? policy : {...policy, roles: []},
    ]),
  );
}

function text(value, limit) {
  return (
    typeof value === 'string' &&
    value.trim() !== '' &&
    Buffer.byteLength(value) <= limit &&
    !/\p{Cc}/u.test(value)
  );
}

function fields(value, allowed) {
  return (
    value &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    Object.keys(value).every(key => allowed.includes(key))
  );
}

function validIcon(icon) {
  return icon === undefined || icon === null || icons.has(icon);
}

function optional(value, limit) {
  return value === undefined || value === null || text(value, limit);
}

export function validateList(value, commandId) {
  const invalid = 'Invalid list response: ' + commandId;
  check(
    fields(value, ['placeholder', 'emptyTitle', 'emptySubtitle', 'items']) &&
      optional(value.placeholder, 120) &&
      optional(value.emptyTitle, 120) &&
      optional(value.emptySubtitle, 200),
    invalid,
  );
  const {items = []} = value;
  check(Array.isArray(items) && items.length <= 64, invalid + ' (items)');
  const ids = new Set();
  for (const item of items) {
    check(
      fields(item, [
        'id',
        'title',
        'subtitle',
        'badge',
        'icon',
        'keywords',
        'actions',
      ]) &&
        text(item.id, 160) &&
        !ids.has(item.id) &&
        text(item.title, 200) &&
        optional(item.subtitle, 300) &&
        optional(item.badge, 40) &&
        validIcon(item.icon),
      invalid + ' (item)',
    );
    ids.add(item.id);
    const {keywords = [], actions = []} = item;
    check(
      Array.isArray(keywords) &&
        keywords.length <= 8 &&
        keywords.every(k => text(k, 80)),
      invalid + ' (keywords)',
    );
    check(
      Array.isArray(actions) && actions.length <= 8,
      invalid + ' (actions)',
    );
    const actionIds = new Set();
    for (const action of actions) {
      check(
        fields(action, ['id', 'title', 'icon', 'closeWindow']) &&
          text(action.id, 64) &&
          !actionIds.has(action.id) &&
          text(action.title, 100) &&
          validIcon(action.icon) &&
          (!Object.hasOwn(action, 'closeWindow') ||
            typeof action.closeWindow === 'boolean'),
        invalid + ' (action)',
      );
      actionIds.add(action.id);
    }
  }
  return items;
}
