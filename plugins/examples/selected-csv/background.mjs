import {anywhere, defineListCommand} from '@anywhere/sdk';

function parseCsvLine(line) {
  const cells = [];
  let current = '';
  let quoted = false;
  for (let index = 0; index < line.length; index++) {
    const ch = line[index];
    if (ch === '"') {
      if (quoted && line[index + 1] === '"') {
        current += '"';
        index++;
      } else {
        quoted = !quoted;
      }
    } else if (ch === ',' && !quoted) {
      cells.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  cells.push(current.trim());
  return cells;
}

async function loadCsv() {
  const input = await anywhere.context.get();
  if (input.kind !== 'resources' || input.items.length !== 1) return null;
  const [item] = input.items;
  if (!item.readable || !item.name.toLowerCase().endsWith('.csv')) return null;
  const stat = await anywhere.resources.stat(item.handle);
  const content = await anywhere.resources.readText(item.handle);
  const lines = content
    .split(/\r\n|\r|\n/)
    .map(line => line.trim())
    .filter(Boolean);
  return {name: item.name, bytes: stat.bytes, lines};
}

export const csv = defineListCommand({
  async query({query}) {
    const loaded = await loadCsv();
    if (!loaded) {
      return {
        placeholder: 'Filter CSV rows…',
        emptyTitle: 'No readable CSV selected',
        emptySubtitle: 'Select a single local .csv file to inspect its rows.',
        items: [],
      };
    }
    const needle = query.trim().toLowerCase();
    const header = loaded.lines[0] ? parseCsvLine(loaded.lines[0]) : [];
    const rows = loaded.lines.slice(1);
    const items = rows
      .map((raw, index) => ({raw, cells: parseCsvLine(raw), row: index + 1}))
      .filter(({raw}) => !needle || raw.toLowerCase().includes(needle))
      .slice(0, 60)
      .map(({raw, cells, row}) => ({
        id: `row-${row}`,
        title: cells[0] || `Row ${row}`,
        subtitle: cells
          .map((cell, col) => `${header[col] ?? `col${col + 1}`}: ${cell}`)
          .join(' · ')
          .slice(0, 200),
        badge: `#${row}`,
        icon: 'file',
        actions: [{id: 'copy-row', title: 'Copy Row', icon: 'copy'}],
        keywords: [raw.slice(0, 120)],
      }));
    return {
      placeholder: `Filter ${loaded.name} (${loaded.bytes ?? 0} bytes)…`,
      emptyTitle: 'No matching CSV rows',
      emptySubtitle: `${loaded.name} has ${rows.length} data rows.`,
      items,
    };
  },
  async action({itemId, actionId}) {
    if (actionId !== 'copy-row') return {message: 'Unknown action'};
    const loaded = await loadCsv();
    const rowIndex = Number(itemId.replace(/^row-/, ''));
    const line = loaded?.lines[rowIndex];
    if (!line) return {message: 'Row unavailable'};
    await anywhere.clipboard.writeText(line);
    return {message: `Copied row #${rowIndex}`, closeWindow: true};
  },
});
