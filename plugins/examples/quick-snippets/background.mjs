import {defineListCommand} from '@anywhere/sdk';

const SNIPPETS = [
  {
    id: 'git-status',
    title: 'git status -sb',
    subtitle: 'Compact branch and working tree status',
    badge: 'Git',
    keywords: ['status', 'branch', 'tree'],
  },
  {
    id: 'git-amend',
    title: 'git commit --amend --no-edit',
    subtitle: 'Fold staged changes into the previous commit',
    badge: 'Git',
    keywords: ['commit', 'amend', 'fixup'],
  },
  {
    id: 'git-log',
    title: 'git log --oneline --graph -n 15',
    subtitle: 'Compact commit graph for recent history',
    badge: 'Git',
    keywords: ['history', 'graph', 'commits'],
  },
  {
    id: 'rg-todo',
    title: 'rg -n "TODO|FIXME" crates apps',
    subtitle: 'Scan Rust sources for open follow-ups',
    badge: 'Search',
    keywords: ['ripgrep', 'todo', 'fixme'],
  },
  {
    id: 'cargo-locked',
    title: 'cargo test --workspace --locked',
    subtitle: 'Verify the Rust workspace with frozen dependencies',
    badge: 'Rust',
    keywords: ['cargo', 'test', 'verify'],
  },
  {
    id: 'ports-listen',
    title: 'lsof -iTCP -sTCP:LISTEN -n -P',
    subtitle: 'List local TCP listeners without DNS resolution',
    badge: 'Shell',
    keywords: ['port', 'network', 'tcp', 'listen'],
  },
];

async function readPins(storage) {
  const saved = await storage.get('pinnedIds');
  return Array.isArray(saved) ? saved.filter(id => typeof id === 'string') : [];
}

export const snippets = defineListCommand({
  async query(rawQuery, {storage}) {
    const pinned = new Set(await readPins(storage));
    const needle = rawQuery.trim().toLowerCase();
    const matched = SNIPPETS.filter(entry => {
      if (!needle) return true;
      return (
        entry.title.toLowerCase().includes(needle) ||
        entry.subtitle.toLowerCase().includes(needle) ||
        entry.badge.toLowerCase().includes(needle) ||
        entry.keywords.some(keyword => keyword.toLowerCase().includes(needle))
      );
    }).sort((a, b) => Number(pinned.has(b.id)) - Number(pinned.has(a.id)));

    return {
      placeholder: 'Search Git, Shell, and Rust snippets...',
      emptyTitle: 'No matching snippets',
      emptySubtitle: 'Try keywords like git, port, or cargo.',
      items: matched.map(entry => ({
        id: entry.id,
        title: entry.title,
        subtitle: entry.subtitle,
        badge: pinned.has(entry.id) ? `${entry.badge} · Pinned` : entry.badge,
        icon: 'code',
        keywords: entry.keywords,
        actions: [
          {id: 'copy', title: 'Copy Snippet', icon: 'copy', closeWindow: true},
          {
            id: pinned.has(entry.id) ? 'unpin' : 'pin',
            title: pinned.has(entry.id) ? 'Unpin Snippet' : 'Pin to Top',
            icon: 'clipboard',
            closeWindow: false,
          },
        ],
      })),
    };
  },

  async action({itemId, actionId}, host) {
    const entry = SNIPPETS.find(item => item.id === itemId);
    if (!entry) return {message: 'Snippet not found', closeWindow: false};
    if (actionId === 'copy') {
      await host.clipboard.writeText(entry.title);
      return {closeWindow: true};
    }
    const pinned = await readPins(host.storage);
    const next =
      actionId === 'pin'
        ? Array.from(new Set([entry.id, ...pinned]))
        : pinned.filter(id => id !== entry.id);
    await host.storage.set('pinnedIds', next);
    return {
      message: actionId === 'pin' ? 'Pinned snippet' : 'Unpinned snippet',
      closeWindow: false,
    };
  },
});
