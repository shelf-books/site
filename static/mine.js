// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

import { ask, celebrate, element, own } from '/assets/common.js';

const page = document.querySelector('main[data-page]');
const [, letter, id] = page?.dataset.page.match(/\/(book|author|new)\/(\d+)/) ?? [];
const language = page?.dataset.page.split('/')[3] ?? '';
const isHere = (entry) => {
  const [, kind, number, code] = entry.page.split('/');
  return kind === letter && number === id && (!code || !language || code === language);
};

const isShown = (edit, values) => {
  const same = values.filter(
    ({ field, edition }) => field === edit.field && edition === edit.edition,
  );
  return edit.value
    ? same.some(({ value }) => value === edit.value)
    : !same.some(({ value }) => value === edit.old);
};

const valuesOf = ({ isbn, values }) =>
  Object.entries({ isbn, ...values }).map(([field, value]) => ({ field, value, edition: isbn }));

/** Places of a batch that nobody decided yet, none if the server does not know it. */
const undecided = async (batch) => {
  const response = await fetch(`/edits/status/${batch}`);
  return (await response.json()).waiting ?? [];
};

/** The page without what browsers and Cloudflare keep of it. */
const renew = async () => {
  const response = await fetch(location.pathname, { cache: 'reload' });
  const fresh = new DOMParser().parseFromString(await response.text(), 'text/html');
  page.replaceChildren(...fresh.querySelector('main').childNodes);
};

const show = async () => {
  const all = own.all();
  const mine = all.filter(isHere);
  if (!letter || !mine.length) return;
  const { say } = await import('/assets/texts.js');
  const kind = { author: 'author', book: 'work', new: 'new' }[letter];
  const { values, editions } = await ask(`/edits/page?kind=${kind}&id=${id}&language=${language}`);
  const shown = [...values, ...editions.flatMap(valuesOf)];
  const edits = mine.flatMap((entry) => entry.edits);
  const open = edits.filter((edit) => !isShown(edit, shown));
  const accepted = edits.length - open.length;
  const batches = [...new Set(open.map(({ batch }) => batch).filter(Boolean))];
  const places = await Promise.all(batches.map(undecided));
  const waiting = open.filter(
    ({ batch, index }) => !batch || places[batches.indexOf(batch)].includes(index),
  );
  own.save(all.flatMap((entry) => {
    if (!mine.includes(entry)) return [entry];
    const left = entry.edits.filter((edit) => waiting.includes(edit));
    return left.length ? [{ ...entry, edits: left }] : [];
  }));
  if (!accepted && !waiting.length) return;

  const rows = waiting.map(({ label, value, old, preview }) =>
    element(
      'li',
      {},
      element('b', {}, label),
      ': ',
      preview ? element('img', { src: preview, width: 80, alt: label }) : value || say('without %s', old),
    ),
  );
  const box = element('aside', { className: 'mine' });
  if (accepted) {
    await renew();
    box.append(element('p', {}, `🎉 ${say('Your changes now live on this page: %s. Thank you!', accepted)}`));
    celebrate();
  }
  if (rows.length) {
    box.append(element('p', {}, say('Your suggestions, only visible to you until they are checked:')), element('ul', {}, ...rows));
  }
  page.prepend(box);
};

show().catch(() => {});
