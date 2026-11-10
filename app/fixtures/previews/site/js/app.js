// A classic script: collect every check, then report them in the title.
window.SITE = { results: {}, pending: 0 };
function report(name, value) {
  SITE.results[name] = value;
  const li = document.createElement('li');
  li.textContent = name + '=' + value;
  document.getElementById('results')?.appendChild(li);
  if (--SITE.pending === 0) {
    const order = ['css', 'img', 'svg', 'js', 'module', 'json', 'marker', 'escape', 'missing', 'storage'];
    document.title = 'site rev=' + document.querySelector('meta[name=rev]').content + ' ' +
      order.map((key) => key + '=' + SITE.results[key]).join(' ');
  }
}
SITE.pending = 10;
window.addEventListener('load', () => {
  document.getElementById('rev').textContent = document.querySelector('meta[name=rev]').content;
  document.getElementById('marker').textContent = window.MARKER;
  report('css', getComputedStyle(document.body).backgroundColor === 'rgb(24, 52, 96)' ? 'ok' : 'missing');
  report('img', document.getElementById('png').naturalWidth > 0 ? 'ok' : 'missing');
  report('svg', document.getElementById('svg').naturalWidth > 0 ? 'ok' : 'missing');
  report('js', 'ok');
  report('marker', window.MARKER);
  // The page's own origin keeps what it stores.
  try {
    localStorage.setItem('scryne-probe', 'kept');
    report('storage', localStorage.getItem('scryne-probe') === 'kept' ? 'ok' : 'lost');
  } catch (e) {
    report('storage', 'err:' + e.name);
  }
  // The module reports itself; give it until now to have run.
  if (!window.MODULE_RAN) report('module', 'missing');
  fetch('data/info.json').then((r) => r.json()).then((j) => report('json', j.ok ? 'ok' : 'bad'))
    .catch((e) => report('json', 'err:' + e));
  // escape.txt is a symlink out of the project folder (made by html-probe.sh).
  fetch('escape.txt').then((r) => report('escape', r.ok ? 'LEAKED' : 'blocked'))
    .catch(() => report('escape', 'blocked'));
  fetch('img/not-there.png').then((r) => report('missing', String(r.status)))
    .catch((e) => report('missing', 'err:' + e));
});
