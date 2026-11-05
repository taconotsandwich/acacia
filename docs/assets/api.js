// Gives each language its own sidebar and a tab to reach it. The URL decides
// which one shows. Without this script every language shares one sidebar, so
// every page stays reachable.
(() => {
  const LANGUAGES = [
    ['csharp', 'C#'],
    ['rust', 'Rust'],
    ['html', 'HTML'],
    ['css', 'CSS'],
  ];
  const folders = LANGUAGES.map(([language]) => language).join('|');
  const onPage = new RegExp(`/api/(${folders})(/|\\.html)`);
  const inLink = new RegExp(`\\bapi/(${folders})/`);
  const current = location.pathname.match(onPage)?.[1] ?? LANGUAGES[0][0];

  const languageOf = (item) => {
    const link = item?.querySelector(':scope > .chapter-link-wrapper > a');
    return link?.getAttribute('href').match(inLink)?.[1];
  };

  // Parts and groups are siblings, so a part takes the language of the group
  // after it. The links above the first part are replaced by the bar below.
  const sidebar = document.querySelector('.sidebar ol.chapter');
  for (const item of sidebar.children) {
    const group = item.classList.contains('part-title') ? item.nextElementSibling : item;
    item.hidden = languageOf(group) !== current;
  }
  // A kind folder has no page, so its label opens it as the arrow beside it does.
  sidebar.addEventListener('click', ({ target }) => {
    if (target.matches('.chapter-link-wrapper > span')) {
      target.closest('li').classList.toggle('expanded');
    }
  });
  // mdBook placed the sidebar's scroll position before the items above were hidden.
  sidebar.querySelector('a.active')?.scrollIntoView({ block: 'nearest' });

  const bar = document.getElementById('mdbook-menu-bar');
  const title = bar.querySelector('.menu-title');
  const home = document.createElement('a');
  home.href = `${path_to_root}index.html`;
  home.textContent = title.textContent;
  title.replaceChildren(home);

  const tabs = document.createElement('nav');
  tabs.className = 'api-tabs';
  tabs.setAttribute('aria-label', 'Language');
  for (const [language, label] of LANGUAGES) {
    const tab = document.createElement('a');
    tab.href = `${path_to_root}api/${language}.html`;
    tab.textContent = label;
    if (language === current) {
      tab.setAttribute('aria-current', 'true');
    }
    tabs.append(tab);
  }
  title.after(tabs);

  const search = document.getElementById('mdbook-search-toggle');
  search.classList.add('api-search');
  search.append('Search');
  bar.querySelector('.right-buttons').append(search);
})();
