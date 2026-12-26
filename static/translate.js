// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

import { ask, celebrate, element, key as reviewer, sendSolved, signedIn } from '/assets/common.js';
import { language as visitor, say } from '/assets/texts.js';

const PROJECTS = { android: say('App'), site: say('Website') };
const PORTION = 50;
const CODE = /^[a-z]{2,3}(-[A-Z]{2})?$/;
const LOADING = say('The texts are loading, try again in a minute.');
const main = document.querySelector('#translate');
const button = (text, onclick, className = 'button') =>
  element('button', { type: 'button', className, onclick }, text);

const nameIn = (language, code) => {
  try {
    return new Intl.DisplayNames([language], { type: 'language' }).of(code);
  } catch {
    return code;
  }
};

/** Drafts stay in this browser until they are sent. */
const drafts = {
  of: (project, language) => JSON.parse(localStorage[`translate-${project}-${language}`] ?? '{}'),
  save: (project, language, texts) => {
    localStorage[`translate-${project}-${language}`] = JSON.stringify(texts);
  },
};

/** English has two plural forms, other languages have one to six. */
const entriesFor = (language, texts) => {
  const { pluralCategories } = new Intl.PluralRules(language).resolvedOptions();
  return texts.flatMap((text) => {
    const [name, form] = text.key.split('#');
    if (!form) return [text];
    if (form !== 'other') return [];
    return pluralCategories.map((category) => ({
      ...text,
      key: `${name}#${category}`,
      form: category,
    }));
  });
};

const labelOf = ({ key, form, limit }) =>
  [key.split('#')[0].replaceAll('_', ' '), form && say('plural form “%s”', form), limit && say('at most %s letters', limit)]
    .filter(Boolean)
    .join(' · ');

const languageList = (project, { total, done }) => {
  const links = Object.entries(done).map(([code, count]) => {
    const own = element('b', { lang: code }, nameIn(code, code));
    const progress = element('small', {}, ` ${nameIn(visitor, code)}, ${Math.floor((100 * count) / total)}%`);
    return element('a', { href: `#${project}/${code}` }, own, progress);
  });
  const other = () => {
    const code = prompt(say('Code of the language, such as “is” or “pt-BR”'))?.trim();
    if (!code) return;
    if (CODE.test(code) && code !== 'en') location.hash = `${project}/${code}`;
    else alert(say('This is not a language code like “is” or “pt-BR”.'));
  };
  return [element('h2', {}, PROJECTS[project]), element('div', { className: 'languages' }, ...links), element('p', {}, button(say('Another language'), other, 'quiet'))];
};

const home = async () => {
  const projects = await ask('/translations');
  const lists = Object.keys(PROJECTS).filter((name) => projects[name]).flatMap((name) => languageList(name, projects[name]));
  const intro = say('Choose your language and improve or add texts of the app and this website. No account needed. Every text is checked by a person before it is used.');
  main.replaceChildren(
    element('section', { className: 'poster violet' }, element('h1', {}, say('Translate Shelf')), element('p', {}, intro)),
    ...(reviewer ? [signedIn(), await queue()] : []),
    ...(lists.length ? lists : [element('p', {}, LOADING)]),
  );
};

const editor = async (project, language) => {
  const { texts, translated } = await ask(`/translations/${project}/${language}`);
  const entries = entriesFor(language, texts);
  const written = drafts.of(project, language);
  const isMissing = ({ key }) => !translated[key];
  const filters = {
    Missing: isMissing,
    All: () => true,
    ...(project === 'android' && { Store: ({ key }) => key.startsWith('store/') }),
    Changed: ({ key }) => key in written,
  };
  let wanted = entries.some(isMissing) ? 'Missing' : 'All';

  const list = element('div');
  const chips = element('div', { className: 'bar' });
  const status = element('p', { className: 'status', role: 'status' });
  const search = element('input', { type: 'search', placeholder: say('Search the texts'), ariaLabel: say('Search the texts') });

  const rowOf = (entry) => {
    const { key, text } = entry;
    const flaw = element('p', { className: 'flaw' });
    const input = element('textarea', {
      value: written[key] ?? translated[key] ?? '',
      rows: 1,
      lang: language,
      dir: 'auto',
      ariaLabel: say('Translation of: %s', text),
    });
    const row = element(
      'article',
      { className: 'field' },
      element('small', { className: 'muted' }, labelOf(entry)),
      element('p', { className: 'english', lang: 'en' }, text),
      input,
      flaw,
    );
    const mark = () => row.classList.toggle('changed', key in written);
    input.oninput = () => {
      const value = input.value.trim();
      if (value && value !== translated[key]) written[key] = value;
      else delete written[key];
      flaw.textContent = '';
      drafts.save(project, language, written);
      mark();
      showBar();
    };
    entry.flaw = flaw;
    mark();
    return row;
  };

  const send = async (event) => {
    event.target.disabled = true;
    status.textContent = say('Sending…');
    const texts = Object.entries(written);
    try {
      for (let start = 0; start < texts.length; start += PORTION) {
        const portion = texts.slice(start, start + PORTION);
        await sendSolved('/translations', { project, language, texts: Object.fromEntries(portion) });
        for (const [key, text] of portion) {
          translated[key] = text;
          delete written[key];
        }
        drafts.save(project, language, written);
      }
      status.textContent = reviewer ? say('Saved.') : say('Thank you! A person checks your texts before they are used.');
      celebrate();
    } catch (error) {
      for (const { key, message } of error.errors ?? []) {
        const entry = entries.find((known) => known.key === key);
        if (entry?.flaw) entry.flaw.textContent = say(message);
      }
      const place = error.errors?.[0]?.key;
      status.textContent = place ? `${place}: ${say(error.message)}` : say(error.message);
    }
    for (const entry of entries) entry.row?.classList.toggle('changed', entry.key in written);
    showBar();
  };

  const showBar = () => {
    const shown = Object.entries(filters).map(([name, isShown]) => {
      const chip = button(`${say(name)} ${entries.filter(isShown).length}`, () => {
        wanted = name;
        show();
      }, 'chip');
      chip.ariaPressed = name === wanted;
      return chip;
    });
    const count = Object.keys(written).length;
    const go = button(`${say('Send')} ${count}`, send, 'button go');
    chips.replaceChildren(...shown, ...(count ? [go] : []));
  };

  const show = () => {
    const query = search.value.trim().toLowerCase();
    const isFound = ({ key, text }) =>
      [key, text, translated[key] ?? ''].some((part) => part.toLowerCase().includes(query));
    const rows = entries.filter((entry) => filters[wanted](entry) && isFound(entry)).map((entry) => {
      entry.row = rowOf(entry);
      return entry.row;
    });
    list.replaceChildren(...(rows.length ? rows : [element('p', {}, say('Nothing here.'))]));
    showBar();
  };

  search.oninput = show;
  main.replaceChildren(
    ...(reviewer ? [signedIn()] : []),
    element('p', {}, element('a', { href: '#' }, say('← All languages'))),
    element('h1', {}, `${PROJECTS[project]}: ${nameIn(visitor, language)}`),
    element('p', { className: 'muted' }, say('Keep placeholders, which start with a percent sign, as they are. Drafts stay in this browser until you send them.')),
    search,
    chips,
    status,
    list,
  );
  show();
};

const queue = async () => {
  const { waiting } = await ask('/translations/queue');
  const box = element('section');
  const groups = Map.groupBy(waiting, ({ place, editor }) => `${place.project} ${place.language} ${editor}`);
  const refresh = async () => box.replaceWith(await queue());

  const settle = async (chosen, take) => {
    const decisions = chosen.map(({ place, text, input }) => ({ place, text, changed: input.value.trim(), take }));
    const errors = [];
    for (let start = 0; start < decisions.length; start += PORTION) {
      const answer = await ask('/translations/queue', JSON.stringify(decisions.slice(start, start + PORTION)));
      errors.push(...answer.errors);
    }
    if (errors.length) alert(errors.map(({ place, message }) => `${place.key}: ${message}`).join('\n'));
    await refresh();
  };

  const rowOf = (change) => {
    const { place, text, source, now } = change;
    change.input = element('textarea', { value: text, rows: 1, lang: place.language, dir: 'auto', ariaLabel: 'Translation' });
    return element(
      'article',
      { className: 'review' },
      element('div', { className: 'what' }, element('small', {}, place.key)),
      element(
        'div',
        {},
        element('p', { className: 'text' }, source ?? 'not in use any more'),
        now ? element('p', { className: 'text', dir: 'auto' }, element('del', {}, now)) : undefined,
        change.input,
      ),
      element(
        'div',
        { className: 'decide' },
        button('✓', () => settle([change], true), 'yes'),
        button('✕', () => settle([change], false), 'no'),
      ),
    );
  };

  const cards = [...groups.values()].map((changes) => {
    const [{ place, added }] = changes;
    const title = element(
      'div',
      {},
      element('h2', {}, `${PROJECTS[place.project] ?? place.project}: ${nameIn('en', place.language)}`),
      element('small', {}, new Date(added * 1000).toLocaleDateString()),
    );
    const actions = element(
      'div',
      { className: 'decide' },
      button(`✓ Accept all ${changes.length}`, () => settle(changes, true), 'yes'),
      button('✕', () => confirm(`Reject all ${changes.length}?`) && settle(changes, false), 'no'),
    );
    return element('section', { className: 'card' }, element('header', {}, title, actions), ...changes.map(rowOf));
  });
  const title = waiting.length ? `Translations to check: ${waiting.length}` : 'No translations to check';
  box.append(element('h2', {}, title), ...cards);
  return box;
};

const open = () => {
  const [project, code = ''] = location.hash.slice(1).split('/');
  const page = PROJECTS[project] && CODE.test(code) ? editor(project, code) : home();
  page.catch((error) => main.replaceChildren(element('p', { className: 'flaw' }, say(error.message))));
};

addEventListener('hashchange', open);
open();
