import assert from 'node:assert/strict';
import test from 'node:test';
import {crc32, inflateRawSync} from 'node:zlib';
import {mkdtemp, mkdir, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {readManifest, parseUniqueJson} from '../tools/manifest.mjs';
import {pack} from '../tools/pack.mjs';

test('pack normalizes the manifest and is deterministic when replacing an output', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'awplugin-cli-'));
  try {
    await mkdir(join(dir, 'dist'));
    const fixture = new URL(
      '../../../crates/anywhere-plugin/tests/fixtures/duplicate-localized-title.json',
      import.meta.url,
    );
    await assert.rejects(
      async () => parseUniqueJson(await readFile(fixture, 'utf8')),
      /Duplicate JSON property/,
    );
    const manifest = JSON.parse(
      await readFile(
        new URL('../templates/background/manifest.json', import.meta.url),
        'utf8',
      ),
    );
    manifest.$schema = 'editor-schema.json';
    await writeFile(join(dir, 'manifest.json'), JSON.stringify(manifest));
    await writeFile(join(dir, 'dist/background.js'), 'export default 1;');
    const inspected = await readManifest(dir);
    const output = join(dir, 'package.awplugin');
    await pack(dir, inspected, output);
    const archive = await readFile(output);
    await pack(dir, inspected, output);
    assert.deepEqual(await readFile(output), archive);
    // Node distributions can ship different deflaters. Pin the normalized
    // payloads and ZIP metadata while requiring identical repeated builds above.
    delete manifest.$schema;
    const entries = [
      ['dist/background.js', 'export default 1;'],
      ['manifest.json', JSON.stringify(manifest, null, 2) + '\n'],
    ];
    let offset = 0;
    for (const [name, expected] of entries) {
      const header = archive.subarray(offset);
      assert.equal(header.readUInt32LE(0), 0x04034b50);
      assert.equal(header.readUInt16LE(6), 0x0800);
      assert.equal(header.readUInt16LE(28), 0);
      const method = header.readUInt16LE(8);
      assert.equal(method, name === 'manifest.json' ? 8 : 0);
      const start = 30 + header.readUInt16LE(26);
      assert.equal(header.toString('utf8', 30, start), name);
      const end = start + header.readUInt32LE(18);
      const data = header.subarray(start, end);
      const payload = method === 8 ? inflateRawSync(data) : data;
      assert.deepEqual(payload, Buffer.from(expected));
      assert.equal(header.readUInt32LE(14), crc32(payload));
      assert.equal(header.readUInt32LE(22), payload.length);
      offset += end;
    }
    assert.equal(archive.readUInt32LE(offset), 0x02014b50);
    const trailer = archive.subarray(-22);
    assert.equal(trailer.readUInt32LE(0), 0x06054b50);
    assert.equal(trailer.readUInt16LE(10), entries.length);
    assert.equal(trailer.readUInt32LE(16), offset);
  } finally {
    await rm(dir, {recursive: true, force: true});
  }
});
