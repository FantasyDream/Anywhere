import assert from 'node:assert/strict';
import {spawn, spawnSync} from 'node:child_process';
import {once} from 'node:events';

const isWindows = process.platform === 'win32';
const child = spawn(isWindows ? 'npm.cmd' : 'npm', ['run', 'dev'], {
  cwd: process.argv[2],
  detached: !isWindows,
  shell: isWindows,
  stdio: ['ignore', 'pipe', 'inherit'],
});
const done = once(child, 'exit');
const controller = new AbortController();
function stop() {
  if (!child.pid) return;
  try {
    if (isWindows) {
      spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], {
        stdio: 'ignore',
      });
    } else {
      process.kill(-child.pid, 'SIGTERM');
    }
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
}
const deadline = setTimeout(() => {
  controller.abort();
  stop();
}, 10000);
try {
  let output = '';
  let base;
  for await (const chunk of child.stdout) {
    output += chunk;
    base = output.match(/Anywhere Mock at (http:\/\/127\.0\.0\.1:\d+)/)?.[1];
    if (base) break;
    if (controller.signal.aborted) break;
  }
  assert.ok(base, output);
  const html = await fetch(base, {signal: controller.signal});
  const markup = await html.text();
  assert.match(markup, /src="\/__mock\.js"/);
  assert.match(markup, /href="\/__styles\/fonts\.css"/);
  const styles = await fetch(new URL('/__styles/controls.css', base), {
    signal: controller.signal,
  });
  assert.match(await styles.text(), /@layer anywhere-framework-controls/);
  const font = await fetch(
    new URL('/__styles/fonts/FiraMono-Regular.ttf', base),
    {signal: controller.signal},
  );
  assert.equal(font.headers.get('content-type'), 'font/ttf');
  assert.ok((await font.arrayBuffer()).byteLength > 1000);
  const script = await fetch(new URL('/__mock.js', base), {
    signal: controller.signal,
  });
  assert.match(await script.text(), /createMock/);
} finally {
  clearTimeout(deadline);
  stop();
  await done;
}
