const ATTRIBUTES = ['placeholder', 'aria-label', 'data-filter', 'data-author'];
const OTHERS = '.shelf, .row, .languages, pre, code, script, style';
const { texts: folder, languages } = document.currentScript.dataset;
const known = ['en', ...languages.split(' ')];
const spoken = navigator.languages.map((tag) => tag.split('-')[0].replace(/^n[bn]$/, 'no'));
const wanted = spoken.find((code) => known.includes(code)) ?? 'en';

const isOwn = (element) => !element.closest(OTHERS);

/** Pages without a language in their address are English, the visitor may prefer another. */
const translate = async () => {
  const response = await fetch(folder + wanted);
  if (!response.ok) return;
  const texts = await response.json();

  const walker = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const { data, parentElement } = walker.currentNode;
    const text = texts[data.trim()];
    if (text && isOwn(parentElement)) walker.currentNode.data = data.replace(data.trim(), () => text);
  }
  for (const name of ATTRIBUTES) {
    for (const element of document.querySelectorAll(`[${name}]`)) {
      const text = texts[element.getAttribute(name)];
      if (text) element.setAttribute(name, text);
    }
  }
  document.documentElement.lang = wanted;
  document.documentElement.dir = ['ar', 'he'].includes(wanted) ? 'rtl' : 'ltr';
};

if (wanted !== 'en') translate();
