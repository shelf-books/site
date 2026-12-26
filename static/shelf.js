// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

const card = (book) => {
  const link = Object.assign(document.createElement('a'), {
    href: `/book/${book.id}/${book.language}`,
    title: [book.authors[0]?.name, book.year].filter(Boolean).join(' · '),
  });
  const cover = book.cover
    ? Object.assign(document.createElement('img'), {
        src: `/book/${book.id}/${book.language}/160.avif`,
        loading: 'lazy',
        alt: '',
      })
    : document.createElement('i');
  const title = Object.assign(document.createElement('span'), { textContent: book.title });
  link.append(cover, title);
  if (book.authors[0]) {
    link.append(Object.assign(document.createElement('small'), {
      textContent: book.authors[0].name,
    }));
  }
  return link;
};

for (const button of document.querySelectorAll('[data-more]')) {
  const shelf = button.previousElementSibling;
  button.hidden = false;
  button.onclick = async () => {
    button.disabled = true;
    const response = await fetch(button.dataset.more);
    if (!response.ok) return (button.disabled = false);
    const shown = new Set([...shelf.querySelectorAll('a')].map((link) => link.pathname));
    const { works } = await response.json();
    const missing = works.filter((book) => !shown.has(`/book/${book.id}/${book.language}`));
    shelf.append(...missing.map(card));
    button.remove();
  };
}
