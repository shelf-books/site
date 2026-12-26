// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

const PLACEHOLDERS = 6;
const list = [...document.querySelectorAll('.books')].at(-1);
const filter = document.querySelector('.filter');
const link = document.querySelector('a[rel=next]');

const load = async (address) => {
  const response = await fetch(address, { priority: 'high' });
  if (!response.ok) throw new Error(response.statusText);
  const page = new DOMParser().parseFromString(await response.text(), 'text/html');
  const books = [...page.querySelectorAll('.books')].at(-1).children;
  return { books, next: page.querySelector('a[rel=next]')?.getAttribute('href') };
};

/** The next page is fetched ahead, as its request would wait behind all the covers. */
const prepare = (address) => {
  const page = load(address);
  page.catch(() => {});
  return page;
};

const placeholder = () => {
  const row = Object.assign(document.createElement('li'), { className: 'row waiting' });
  row.append(document.createElement('i'), document.createElement('div'));
  return row;
};

let upcoming = prepare(link.href);

const append = async () => {
  const waiting = Array.from({ length: PLACEHOLDERS }, placeholder);
  list.append(...waiting);
  list.ariaBusy = true;
  try {
    const { books, next } = await upcoming.catch(() => load(link.href));
    if (next) upcoming = prepare(next);
    waiting[0].before(...books);
    if (!next) return link.remove();
    link.href = next;
    observer.observe(link);
  } finally {
    waiting.forEach((row) => row.remove());
    list.ariaBusy = false;
  }
};

const observer = new IntersectionObserver(
  ([{ isIntersecting }]) => {
    if (!isIntersecting || filter?.value) return;
    observer.unobserve(link);
    append().catch(() => {});
  },
  { rootMargin: '1200px' },
);

observer.observe(link);
