#!/usr/bin/env node
import {cp, mkdir, readFile, writeFile, rm} from 'node:fs/promises';
import {parseArgs} from 'node:util';
import {check, readManifest} from './manifest.mjs';
import {pack, validateBuilt} from './pack.mjs';
import {dirname, resolve, relative, basename, isAbsolute} from 'node:path';
import {fileURLToPath} from 'node:url';

check(
  Number(process.versions.node.split('.')[0]) >= 22,
  'Anywhere CLI requires Node.js 22 or newer',
);
const sdk = resolve(dirname(fileURLToPath(import.meta.url)), '..');
async function init(destination, template) {
  const native = template === 'native';
  const background = template === 'background';
  const listTemplate = template === 'list';
  const target = resolve(destination),
    inside = relative(sdk, target);
  if (!inside || (!inside.startsWith('..') && !isAbsolute(inside)))
    throw new Error('Choose a directory outside the SDK.');
  const slug = basename(target);
  if (!/^[a-z][a-z0-9-]{0,47}$/.test(slug))
    throw new Error(
      'Use a directory name such as my-tool (lowercase letters, numbers and hyphens).',
    );
  const displayName = slug
    .split('-')
    .filter(Boolean)
    .map(word => word[0].toUpperCase() + word.slice(1))
    .join(' ');
  await mkdir(dirname(target), {recursive: true});
  await mkdir(target).catch(error => {
    if (error.code === 'EEXIST')
      throw new Error('Destination already exists. Choose a new directory.');
    throw error;
  });
  try {
    await cp(resolve(sdk, 'templates', template), target, {recursive: true});
    if (listTemplate) {
      const sharedTemplateRoot = resolve(sdk, 'templates/background');
      for (const entry of ['package.json', 'tsconfig.json', 'build.mjs']) {
        await cp(resolve(sharedTemplateRoot, entry), resolve(target, entry));
      }
    }
    await readFile(
      resolve(sdk, native ? 'dist/native.js' : 'dist/background.js'),
    ).catch(() => {
      throw new Error(
        'Plugin SDK is not built yet. Run `npm run build` in plugins/plugin-sdk first.',
      );
    });
    const vendor = resolve(target, 'vendor/plugin-sdk');
    await mkdir(vendor, {recursive: true});
    for (const entry of [
      'dist',
      'styles',
      'tools',
      'package.json',
      'README.md',
      'LICENSE',
    ]) {
      await cp(resolve(sdk, entry), resolve(vendor, entry), {recursive: true});
    }
    const schemas = resolve(vendor, 'schemas');
    await mkdir(schemas);
    for (const name of [
      'web-plugin-manifest.schema.json',
      'web-plugin-manifest-editor.schema.json',
      'web-plugin-bridge.schema.json',
      ...(native
        ? [
            'native-plugin-bridge.schema.json',
            'native-plugin-manifest.schema.json',
            'native-plugin-manifest-editor.schema.json',
          ]
        : []),
    ]) {
      await cp(resolve(sdk, 'schemas', name), resolve(schemas, name)).catch(
        error => {
          if (error.code !== 'ENOENT') throw error;
          return cp(
            resolve(sdk, '../../resources', name),
            resolve(schemas, name),
          );
        },
      );
    }
    const skill = resolve(target, '.agents/skills/anywhere-plugin-dev');
    await mkdir(skill, {recursive: true});
    await cp(resolve(sdk, 'tools/skill/SKILL.md'), resolve(skill, 'SKILL.md'));
    const pkg = JSON.parse(
      await readFile(resolve(target, 'package.json'), 'utf8'),
    );
    pkg.name = `anywhere-${slug}`;
    pkg.devDependencies['@anywhere/sdk'] = 'file:vendor/plugin-sdk';
    pkg.scripts.pack = `anywhere-plugin pack --output output/${slug}.awplugin`;
    pkg.scripts.validate = 'anywhere-plugin validate';
    pkg.scripts.test = 'anywhere-plugin test';
    pkg.scripts.dev = 'npm run build && anywhere-plugin test';
    await writeFile(
      resolve(target, 'package.json'),
      JSON.stringify(pkg, null, 2) + '\n',
    );
    await writeFile(
      resolve(target, '.gitignore'),
      'node_modules/\ndist/\noutput/\n.DS_Store\n',
    );
    const manifest = JSON.parse(
      await readFile(resolve(target, 'manifest.json'), 'utf8'),
    );
    const templateId = manifest.id;
    const templateName = manifest.name;
    manifest.id = `dev.example.${slug}`;
    if (background) {
      const templateRoot = resolve(sdk, 'templates/background');
      const source = await readFile(
        resolve(templateRoot, 'src/main.ts'),
        'utf8',
      );
      const backgroundManifest = JSON.parse(
        await readFile(resolve(templateRoot, 'manifest.json'), 'utf8'),
      );
      const backgroundSource = 'src/main.ts';
      await writeFile(
        resolve(target, backgroundSource),
        source.replaceAll(backgroundManifest.id, manifest.id),
      );
      const updated = JSON.parse(
        JSON.stringify(backgroundManifest).replaceAll(
          `plugin.${backgroundManifest.id}.`,
          `plugin.${manifest.id}.`,
        ),
      );
      manifest.background = updated.background;
      manifest.permissions = updated.permissions;
      manifest.commands = updated.commands;
    }
    if (native) {
      const sourcePath = resolve(target, 'src/main.ts');
      const source = await readFile(sourcePath, 'utf8');
      await writeFile(
        sourcePath,
        source
          .replace(
            `const PLUGIN_ID = '${templateId}';`,
            `const PLUGIN_ID = '${manifest.id}';`,
          )
          .replace(
            `const PLUGIN_NAME = '${templateName}';`,
            `const PLUGIN_NAME = '${displayName}';`,
          ),
      );
    } else {
      manifest.$schema =
        './vendor/plugin-sdk/schemas/web-plugin-manifest-editor.schema.json';
    }
    manifest.name = manifest.commands[0].title = displayName;
    await writeFile(
      resolve(target, 'manifest.json'),
      JSON.stringify(manifest, null, 2) + '\n',
    );
  } catch (error) {
    await rm(target, {recursive: true, force: true});
    throw error;
  }
  const instructions =
    native || listTemplate
      ? 'npm run build\nnpm run validate\nnpm run pack'
      : 'npm run build\nnpm run pack';
  const guidance = native
    ? 'Edit src/main.ts for business logic. This workspace runs without a WebView.'
    : listTemplate
      ? 'Edit src/main.ts to filter phrases and handle explicit copy actions. This workspace runs without a WebView.'
      : 'Edit src/main.ts for business logic.';
  process.stdout.write(
    `Created ${target}\n\ncd ${destination}\nnpm install --ignore-scripts\n${instructions}\n\n${guidance}\n`,
  );
}

const usage =
  'Usage: anywhere-plugin init <dir> [--background | --template native | --template list] | validate [dir] [--built] | pack [dir] --output <file.awplugin> | test [dir]';

try {
  const [command, ...args] = process.argv.slice(2);
  const commands = {
    init: {
      background: {type: 'boolean'},
      template: {type: 'string'},
    },
    validate: {built: {type: 'boolean'}},
    pack: {output: {type: 'string'}},
    test: {},
  };
  if (command === '--help' || !command) {
    process.stdout.write(usage + '\n');
  } else {
    check(Object.hasOwn(commands, command), usage);
    const {positionals, values, tokens} = parseArgs({
      args,
      allowPositionals: true,
      options: commands[command],
      tokens: command === 'init',
    });
    check(positionals.length <= 1, usage);
    const [directory = '.'] = positionals;
    if (command === 'init') {
      const options = tokens.filter(token => token.kind === 'option');
      check(
        positionals.length === 1 &&
          options.length <= 1 &&
          (values.template === undefined ||
            ['native', 'list'].includes(values.template)),
        usage,
      );
      await init(directory, values.template ?? options[0]?.name ?? 'native');
    } else {
      const project = resolve(directory);
      const manifest = await readManifest(project, message =>
        process.stderr.write(`Warning: ${message}\n`),
      );
      if (command === 'pack') {
        check(values.output, usage);
        const size = await pack(project, manifest, values.output);
        process.stdout.write(
          `Built ${resolve(values.output)} (${size} bytes)\n`,
        );
      } else if (command === 'test') {
        const {testProject} = await import('./test-project.mjs');
        await testProject(project, manifest);
      } else {
        if (values.built) await validateBuilt(project, manifest);
        process.stdout.write(`Manifest valid: ${manifest.id}\n`);
      }
    }
  }
} catch (error) {
  process.stderr.write(`${error.message}\n`);
  process.exitCode = 1;
}
