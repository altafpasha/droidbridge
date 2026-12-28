import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import { STATIC_PAGE_SEARCH_ITEMS } from '../data/site';

export const GET: APIRoute = async () => {
  const docs = await getCollection('docs');

  const docEntries = docs
    .sort((a, b) => a.data.order - b.data.order)
    .map((doc) => {
      const cleanBody = (doc.body ?? '')
        .replace(/```[\s\S]*?```/g, ' ')
        .replace(/`([^`]+)`/g, '$1')
        .replace(/[#>*_\-|]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim()
        .slice(0, 1200);

      return {
        title: doc.data.title,
        description: doc.data.description,
        url: `/docs/${doc.id}/`,
        section: `Docs · ${doc.data.section}`,
        content: `${doc.data.keywords.join(' ')} ${cleanBody}`,
      };
    });

  const payload = [...docEntries, ...STATIC_PAGE_SEARCH_ITEMS];

  return new Response(JSON.stringify(payload), {
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
    },
  });
};
