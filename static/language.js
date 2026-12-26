// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

import { language, texts } from '/assets/texts.js';

const ATTRIBUTES = ['placeholder', 'aria-label', 'alt', 'data-filter', 'data-author'];
const OTHERS = '.shelf, .row, .languages, #edit, #review, #translate, pre, code, script, style';

const translate = () => {
  const walker = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const { data, parentElement } = walker.currentNode;
    const text = texts[data.trim()];
    if (text && !parentElement.closest(OTHERS)) {
      walker.currentNode.data = data.replace(data.trim(), () => text);
    }
  }
  for (const name of ATTRIBUTES) {
    for (const element of document.querySelectorAll(`[${name}]`)) {
      const text = texts[element.getAttribute(name)];
      if (text) element.setAttribute(name, text);
    }
  }
  document.documentElement.lang = language;
  document.documentElement.dir = ['ar', 'he'].includes(language) ? 'rtl' : 'ltr';
};

/** The server moves a book or subject that has no page in the language to an existing one. */
const linkOwnEditions = () => {
  for (const link of document.querySelectorAll('.shelf a, .home h2 a, .pictures a, .subjects a')) {
    link.href = link.href.replace(/\/en$/, `/${language}`);
  }
};

if (language !== 'en') {
  translate();
  linkOwnEditions();
}
