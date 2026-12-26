// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

import { say } from '/assets/texts.js';

const TOKENS = {
  command: /^(?:cargo|claude|curl|gem|go|npm|pip)\b/,
  key: /"[^"\n]*"(?=:)|\b[\w-]+(?==(?!=))|\b\w+(?=: )/,
  url: /"https?:[^"\n]*"|'https?:[^'\n]*'|https?:[^\s"'<]+/,
  string: /"[^"\n]*"|'[^'\n]*'/,
  comment: /(?<=\s)(?:#|\/\/).*/,
  flag: /(?<=\s)--[\w-]+/,
  keyword: /\b(?:await|const|false|for|from|import|in|let|of|require|true)\b|(?<=&lt;)\w+/,
  function: /\b\w+!?(?=\()/,
  type: /\b[A-Z]\w+/,
  number: /\b\d+(?:\.\d+)?\b/,
};
const PATTERN = Object.entries(TOKENS).map(([kind, token]) => `(?<${kind}>${token.source})`);
const ANY_TOKEN = new RegExp(PATTERN.join('|'), 'gm');

const highlightUrl = (html) =>
  html
    .replace(/(\?|&amp;)(\w+)=/g, '$1<span class=key>$2</span>=')
    .replace(/\{[^}]+\}/g, '<span class=number>$&</span>');

const highlight = (html) =>
  html.replace(ANY_TOKEN, (text, ...details) => {
    const [kind] = Object.entries(details.at(-1)).find(([, match]) => match !== undefined);
    return `<span class=${kind}>${kind === 'url' ? highlightUrl(text) : text}</span>`;
  });

const rewrite = (selector, change) => {
  for (const code of document.querySelectorAll(selector)) code.innerHTML = change(code.innerHTML);
};

const button = (text, onclick) =>
  Object.assign(document.createElement('button'), { type: 'button', textContent: text, onclick });

const addCopy = (figure) => {
  const copy = button(say('Copy'), async () => {
    await navigator.clipboard.writeText(figure.querySelector('pre').textContent);
    copy.textContent = say('Copied');
    setTimeout(() => (copy.textContent = say('Copy')), 1500);
  });
  figure.querySelector('figcaption').append(copy);
};

const addTabs = (tabs) => {
  const bar = document.createElement('figcaption');
  const sections = [...tabs.children];

  const show = (shown) => {
    sections.forEach((section, index) => {
      section.hidden = section !== shown;
      bar.children[index].ariaPressed = section === shown;
    });
  };

  for (const section of sections) {
    const title = section.querySelector('h3');
    bar.append(button(title.textContent, () => show(section)));
    title.remove();
  }

  tabs.prepend(bar);
  tabs.classList.add('code');
  show(sections[0]);
};

const followScroll = () => {
  const links = [...document.querySelectorAll('.guide nav a[href^="#"]')];

  const observer = new IntersectionObserver(
    (entries) => {
      const entered = entries.find((entry) => entry.isIntersecting);
      if (!entered) return;
      for (const link of links) {
        link.ariaCurrent = link.hash === `#${entered.target.id}` ? 'true' : null;
      }
    },
    { rootMargin: '0px 0px -75%' },
  );

  for (const link of links) observer.observe(document.querySelector(link.hash));
};

rewrite('.guide :is(pre, td) code', highlight);
rewrite('.call > code', highlightUrl);
document.querySelectorAll('.guide figure').forEach(addCopy);
document.querySelectorAll('.tabs').forEach(addTabs);
followScroll();
