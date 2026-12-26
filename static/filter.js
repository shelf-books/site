// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

for (const list of document.querySelectorAll('[data-filter]')) {
  const input = Object.assign(document.createElement('input'), {
    type: 'search',
    placeholder: list.dataset.filter,
  });
  input.setAttribute('aria-label', list.dataset.filter);
  input.className = 'filter';
  input.oninput = () => {
    const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    for (const item of list.children) {
      const text = item.textContent.toLowerCase();
      item.hidden = !words.every((word) => text.includes(word));
    }
  };
  list.before(input);
}
