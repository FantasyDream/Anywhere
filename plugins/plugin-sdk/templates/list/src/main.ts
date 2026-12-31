import {defineListCommand, type PluginListItem} from '@anywhere/sdk';

const phraseItems = [
  {
    id: 'thanks',
    title: 'Thank you',
    keywords: ['gratitude'],
  },
  {
    id: 'welcome',
    title: "You're welcome",
    keywords: ['reply'],
  },
  {
    id: 'follow-up',
    title: 'I will follow up shortly',
    keywords: ['status', 'update'],
  },
  {
    id: 'ready',
    title: 'Ready when you are',
    keywords: ['schedule', 'start'],
  },
];

export const phrases = defineListCommand({
  query(query) {
    const term = query.trim().toLowerCase();
    const items = phraseItems
      .filter(
        item =>
          !term ||
          item.title.toLowerCase().includes(term) ||
          item.keywords.some(keyword => keyword.toLowerCase().includes(term)),
      )
      .map((item): PluginListItem => ({
        id: item.id,
        title: item.title,
        icon: 'clipboard',
        actions: [
          {
            id: 'copy',
            title: 'Copy phrase',
            icon: 'copy',
            closeWindow: true,
          },
        ],
      }));
    return {
      placeholder: 'Filter phrases',
      emptyTitle: 'No matching phrases',
      items,
    };
  },
  async action({itemId, actionId}, host) {
    const item = phraseItems.find(candidate => candidate.id === itemId);
    if (!item || actionId !== 'copy') {
      return {message: 'That phrase action is unavailable.'};
    }
    await host.clipboard.writeText(item.title);
    return {closeWindow: true};
  },
});
