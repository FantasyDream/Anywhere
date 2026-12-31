import {lstat, readFile} from 'node:fs/promises';
import {join} from 'node:path';

export const maxManifestBytes = 128 * 1024;
const schemaUrl = new URL(
  '../schemas/web-plugin-manifest-editor.schema.json',
  import.meta.url,
);
const repositorySchema = new URL(
  '../../../resources/web-plugin-manifest-editor.schema.json',
  import.meta.url,
);
const nativeSchemaUrl = new URL(
  '../schemas/native-plugin-manifest.schema.json',
  import.meta.url,
);
const nativeRepositorySchema = new URL(
  '../../../resources/native-plugin-manifest.schema.json',
  import.meta.url,
);

export function check(condition, message) {
  if (!condition) throw new Error(message);
}

// Scan the syntax before JSON.parse can collapse a repeated property. Decode
// string keys so an escaped spelling cannot bypass the uniqueness check.
export function parseUniqueJson(source) {
  const token =
    /[ \t\r\n]*("(?:[^"\\]|\\["\\/bfnrt]|\\u[0-9a-fA-F]{4})*"|[{}[\]:,]|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?|true|false|null)/y;
  function next() {
    return token.exec(source)?.[1];
  }
  function value(first, depth) {
    check(depth < 128, 'JSON nesting exceeds the limit');
    if (first === '{') {
      const keys = new Set();
      let key = next();
      if (key === '}') return;
      for (;;) {
        check(key?.startsWith('"'), 'Expected a JSON property name');
        const name = JSON.parse(key);
        check(!/\p{Cs}/u.test(name), 'Invalid Unicode surrogate in JSON key');
        check(!keys.has(name), `Duplicate JSON property: ${name}`);
        keys.add(name);
        check(next() === ':', 'Expected a JSON property value');
        value(next(), depth + 1);
        const separator = next();
        if (separator === '}') return;
        check(separator === ',', 'Expected a JSON object separator');
        key = next();
      }
    }
    if (first === '[') {
      let item = next();
      if (item === ']') return;
      for (;;) {
        value(item, depth + 1);
        const separator = next();
        if (separator === ']') return;
        check(separator === ',', 'Expected a JSON array separator');
        item = next();
      }
    }
    check(first && !'];}:,'.includes(first), 'Expected a JSON value');
    if (first.startsWith('"')) {
      check(
        !/\p{Cs}/u.test(JSON.parse(first)),
        'Invalid Unicode surrogate in JSON string',
      );
    }
  }
  value(next(), 0);
  return JSON.parse(source);
}

const isObject = value =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

// Only the JSON Schema keywords emitted for the Manifest DTO are needed here.
function schemaIssue(shape, value, at, root) {
  if (shape.$ref)
    return schemaIssue(
      root.$defs[shape.$ref.slice('#/$defs/'.length)],
      value,
      at,
      root,
    );
  const options = shape.anyOf ?? shape.oneOf;
  if (options && !options.some(option => !schemaIssue(option, value, at, root)))
    return `${at} has an invalid shape`;
  const types = [shape.type].flat();
  const matchingType = type => {
    switch (type) {
      case 'object':
        return isObject(value);
      case 'array':
        return Array.isArray(value);
      case 'integer':
        return Number.isSafeInteger(value);
      case 'null':
        return value === null;
      case undefined:
        return true;
      default:
        return typeof value === type;
    }
  };
  if (!types.some(matchingType)) return `${at} has an invalid type`;
  if (Object.hasOwn(shape, 'const') && value !== shape.const)
    return `${at} must be ${JSON.stringify(shape.const)}`;
  if (shape.enum && !shape.enum.includes(value))
    return `${at} is not a supported value`;
  if (Array.isArray(value)) {
    if (value.length > (shape.maxItems ?? Infinity))
      return `${at} has too many entries`;
    for (const [index, item] of value.entries()) {
      const error = schemaIssue(
        shape.items ?? {},
        item,
        `${at}[${index}]`,
        root,
      );
      if (error) return error;
    }
  } else if (isObject(value)) {
    for (const name of shape.required ?? [])
      if (!Object.hasOwn(value, name)) return `${at}.${name} is required`;
    for (const [name, item] of Object.entries(value)) {
      const property =
        shape.properties && Object.hasOwn(shape.properties, name)
          ? shape.properties[name]
          : shape.additionalProperties;
      if (property === false) return `${at}.${name} is unknown`;
      if (property) {
        const error = schemaIssue(property, item, `${at}.${name}`, root);
        if (error) return error;
      }
    }
  }
  return undefined;
}

const segment = value => /^[a-z][a-z0-9_-]{0,63}$/.test(value);
const namespace = value =>
  value.length <= 160 && value.includes('.') && value.split('.').every(segment);
const exportName = value => /^[$a-zA-Z_][$a-zA-Z_0-9]{0,63}$/.test(value);
const label = (value, max) =>
  value.trim() !== '' &&
  Buffer.byteLength(value) <= max &&
  !/\p{Cc}|\p{Cs}/u.test(value);
const unique = values => new Set(values).size === values.length;
const recordUnique = (seen, value) => {
  if (seen.has(value)) return false;
  seen.add(value);
  return true;
};
const languageTag = value => {
  if (typeof value !== 'string' || Buffer.byteLength(value) > 35) return false;
  const parts = value.split('-');
  return (
    parts.length >= 1 &&
    /^[A-Za-z]{2,8}$/.test(parts[0]) &&
    parts.slice(1).every(part => /^[A-Za-z0-9]{1,8}$/.test(part))
  );
};
const validateLocalized = (titles, what) => {
  if (titles === undefined) return;
  check(isObject(titles), `Invalid localized ${what}`);
  const languages = Object.keys(titles);
  check(languages.length <= 32, `Too many localized ${what}`);
  const seen = new Set();
  for (const language of languages)
    check(
      languageTag(language) &&
        recordUnique(seen, language.toLowerCase()) &&
        label(titles[language], 200),
      `Invalid localized ${what}`,
    );
};
const knownContext = new Set([
  'core.text',
  'core.url',
  'core.file',
  'core.directory',
  'core.file_selection',
]);
const nativeInputPolicies = new Set(['none', 'optional', 'required']);
const semver =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

export function checkAssetPath(path) {
  const parts = path.split('/');
  check(
    Buffer.byteLength(path) <= 1024 && parts.length <= 16,
    `Invalid asset path: ${path}`,
  );
  for (const part of parts) {
    check(
      part &&
        Buffer.byteLength(part) <= 255 &&
        !/[. ]$/.test(part) &&
        !/[\\:<>"|?*%#\p{Cc}\p{Cs}]/u.test(part),
      `Non-portable asset path: ${path}`,
    );
    check(
      !/^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])$/iu.test(
        part.split('.')[0],
      ),
      `Reserved asset path: ${path}`,
    );
  }
}

function validateSemantics(manifest, schema, warn) {
  const {id, name, version, platforms, background, icon, permissions} =
    manifest;
  const commands = manifest.commands ?? [];
  const resolvers = background?.resolvers ?? [];
  check(
    namespace(id) &&
      !['core', 'anywhere', 'first-party', 'web', 'plugin'].includes(
        id.split('.')[0],
      ),
    'Invalid or reserved plugin id',
  );
  check(label(name, 200), 'Invalid plugin name');
  const parsed = semver.exec(version);
  check(
    version.length <= 128 &&
      parsed &&
      parsed.slice(1, 4).every(part => BigInt(part) <= 0xffffffffffffffffn) &&
      !parsed[4]?.split('.').some(part => /^0\d+$/.test(part)),
    'Invalid SemVer package version',
  );
  check(
    platforms.length && unique(platforms),
    'Expected unique supported platforms',
  );
  check(background, 'API 2 requires a background entry');
  if (background) {
    checkAssetPath(background.entry);
    check(
      /\.m?js$/.test(background.entry),
      'Background entry must be compiled JavaScript',
    );
    if (!background.entry.startsWith('dist/'))
      warn(
        `Background entry ${background.entry} is outside dist/; pack only includes files under dist/.`,
      );
  }
  if (icon !== null && icon !== undefined) {
    checkAssetPath(icon);
    check(icon.endsWith('.png'), 'Package icon must be PNG');
    if (!icon.startsWith('dist/'))
      warn(
        `Icon ${icon} is outside dist/; pack only includes files under dist/.`,
      );
  }
  const ownedPrefix = `plugin.${id}.`;
  const permissionNames = permissions.map(permission => permission.name);
  check(unique(permissionNames), 'Duplicate permission');
  const contextTypes =
    permissions.find(permission => permission.name === 'context.read')?.types ??
    [];
  const types = (values, min, max) =>
    values.length >= min &&
    values.length <= max &&
    unique(values) &&
    values.every(namespace);
  check(
    !permissionNames.includes('context.read') ||
      (types(contextTypes, 1, 16) &&
        contextTypes.every(
          type => knownContext.has(type) || type.startsWith(ownedPrefix),
        )),
    'Invalid Context projection types',
  );
  const origins = permissions.find(
    permission => permission.name === 'url.open',
  )?.origins;
  if (origins && !(origins.length === 1 && origins[0] === '*')) {
    check(
      origins.length >= 1 && origins.length <= 16,
      'Expected up to 16 URL origins',
    );
    const canonical = origins.map(origin => {
      check(
        Buffer.byteLength(origin) <= 8192 &&
          /^https?:\/\/[^/?#@*\\\s]+$/i.test(origin) &&
          !/\p{Cc}|\p{Cs}/u.test(origin),
        'URL grant must be an exact HTTP(S) origin',
      );
      let parsed;
      try {
        parsed = new URL(origin);
      } catch {
        throw new Error('URL grant must be an exact HTTP(S) origin');
      }
      check(
        Buffer.byteLength(parsed.href) <= 8192 &&
          (parsed.protocol === 'http:' || parsed.protocol === 'https:') &&
          !parsed.username &&
          !parsed.password,
        'URL grant must be an exact HTTP(S) origin',
      );
      return parsed.origin;
    });
    check(unique(canonical), 'Duplicate URL origin');
  }
  if (permissionNames.some(permission => permission === 'resources.read')) {
    check(
      contextTypes.includes('core.file') &&
        commands.some(command => command.accepts?.includes('core.file')),
      'File grants require context.read for core.file and a command that accepts it',
    );
  }
  check(
    resolvers.length <= 16 && unique(resolvers.map(resolver => resolver.id)),
    'Too many or duplicate resolvers',
  );
  for (const resolver of resolvers) {
    check(
      segment(resolver.id) &&
        exportName(resolver.entrypoint) &&
        types(resolver.accepts, 1, 8) &&
        types(resolver.produces, 1, 8) &&
        resolver.accepts.every(type => contextTypes.includes(type)) &&
        resolver.produces.every(type => type.startsWith(ownedPrefix)),
      `Invalid resolver: ${resolver.id}`,
    );
  }
  check(
    commands.length <= 32 &&
      (commands.length || resolvers.length) &&
      unique(commands.map(command => command.id)),
    'Expected 1..32 unique commands or at least one resolver',
  );
  for (const command of commands) {
    const {
      id,
      entrypoint,
      runtime,
      title,
      localizedTitles = {},
      subtitle,
      icon,
      accepts = [],
      keywords = [],
      inputMatchers = [],
    } = command;
    check(segment(id), `Invalid command id: ${id}`);
    check(
      (runtime === 'background' || runtime === 'list') &&
        exportName(entrypoint),
      `Missing or invalid command entrypoint: ${id}`,
    );
    const localizedEntries = Object.entries(localizedTitles);
    check(
      label(title, 200) &&
        localizedEntries.length <= 32 &&
        unique(localizedEntries.map(([language]) => language.toLowerCase())) &&
        localizedEntries.every(
          ([language, text]) =>
            language.length <= 35 &&
            /^[a-z]{2,8}(?:-[a-z0-9]{1,8})*$/i.test(language) &&
            label(text, 200),
        ),
      `Invalid command title: ${id}`,
    );
    check(
      subtitle === null || subtitle === undefined || label(subtitle, 200),
      `Invalid command subtitle: ${id}`,
    );
    check(
      icon === null || icon === undefined || label(icon, 64),
      `Invalid command icon: ${id}`,
    );
    if (icon && !schema['x-anywhere-commandIcons'].includes(icon))
      warn(`Command ${id} uses unknown icon ${icon}. Anywhere displays code.`);
    check(
      types(accepts, command.requireContext ? 1 : 0, 16),
      `Invalid command Context types: ${id}`,
    );
    check(
      keywords.length <= 16 &&
        unique(keywords) &&
        keywords.every(word => label(word, 100)),
      `Invalid command keywords: ${id}`,
    );
    check(
      unique(inputMatchers) &&
        (!command.requireInputMatch || inputMatchers.length) &&
        (!inputMatchers.length ||
          (contextTypes.includes('core.text') &&
            accepts.includes('core.text'))),
      `Invalid input matchers: ${id}`,
    );
  }
}

export async function readManifest(project, warn = () => {}) {
  const file = join(project, 'manifest.json');
  const stat = await lstat(file);
  check(
    stat.isFile() && stat.size <= maxManifestBytes,
    'Manifest must be a regular file up to 128 KiB',
  );
  const bytes = await readFile(file);
  check(bytes.length <= maxManifestBytes, 'Manifest exceeds 128 KiB');
  const manifest = parseUniqueJson(
    new TextDecoder('utf-8', {fatal: true, ignoreBOM: true}).decode(bytes),
  );
  if (
    manifest?.apiVersion === '1' &&
    manifest?.schemaVersion === 1 &&
    !manifest.background &&
    typeof manifest.entry === 'string' &&
    /\.m?js$/.test(manifest.entry) &&
    (Array.isArray(manifest.resolvers) ||
      Array.isArray(manifest.commands) ||
      Array.isArray(manifest.platforms))
  ) {
    validateNativeManifest(manifest);
    const nativeSchema = JSON.parse(
      await readFile(nativeSchemaUrl, 'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
        return readFile(nativeRepositorySchema, 'utf8');
      }),
    );
    const nativeError = schemaIssue(
      nativeSchema,
      manifest,
      'manifest',
      nativeSchema,
    );
    check(!nativeError, nativeError);
    return manifest;
  }
  const schema = JSON.parse(
    await readFile(schemaUrl, 'utf8').catch(error => {
      if (error.code !== 'ENOENT') throw error;
      return readFile(repositorySchema, 'utf8');
    }),
  );
  if (manifest?.apiVersion === '1')
    throw new Error('Rebuild the package with the Anywhere API 2 SDK');
  const error = schemaIssue(schema, manifest, 'manifest', schema);
  check(!error, error);
  validateSemantics(manifest, schema, warn);
  return manifest;
}

function validateNativeManifest(manifest) {
  const {
    id,
    name,
    version,
    platforms,
    entry,
    icon,
    permissions = [],
    storageKeys = [],
    resolvers = [],
    commands = [],
  } = manifest;
  check(
    namespace(id) &&
      !['core', 'anywhere', 'first-party', 'web', 'native', 'plugin'].includes(
        id.split('.')[0],
      ),
    'Invalid or reserved native plugin id',
  );
  check(label(name, 200), 'Invalid native plugin name');
  const parsedVersion =
    typeof version === 'string' ? semver.exec(version) : undefined;
  check(
    parsedVersion &&
      Buffer.byteLength(version) <= 128 &&
      parsedVersion
        .slice(1, 4)
        .every(part => BigInt(part) <= 0xffffffffffffffffn) &&
      !parsedVersion[4]?.split('.').some(part => /^0\d+$/.test(part)),
    'Invalid native package version',
  );
  check(
    Array.isArray(platforms) &&
      platforms.length > 0 &&
      unique(platforms) &&
      platforms.every(platform => ['macos', 'windows'].includes(platform)),
    'Invalid native platforms',
  );
  checkAssetPath(entry);
  check(/\.m?js$/.test(entry), 'Native entry must be compiled JavaScript');
  if (icon !== null && icon !== undefined) {
    check(typeof icon === 'string', 'Native icon must be a string');
    checkAssetPath(icon);
    check(icon.endsWith('.png'), 'Native icon must be PNG');
  }
  check(
    Array.isArray(storageKeys) &&
      storageKeys.length <= 16 &&
      unique(storageKeys) &&
      storageKeys.every(segment),
    'Invalid native storage keys',
  );
  check(
    Array.isArray(permissions) && permissions.length <= 16,
    'Invalid permissions',
  );
  const permissionNames = new Set();
  let contextTypes = [];
  for (const permission of permissions) {
    check(
      isObject(permission) &&
        [
          'context.read',
          'clipboard.writeText',
          'storage.local',
          'network.https',
        ].includes(permission.name),
      'Unsupported native permission',
    );
    check(!permissionNames.has(permission.name), 'Duplicate native permission');
    permissionNames.add(permission.name);
    if (permission.name === 'context.read') {
      check(
        Array.isArray(permission.types) &&
          permission.types.length >= 1 &&
          permission.types.length <= 16 &&
          unique(permission.types) &&
          permission.types.every(
            type =>
              namespace(type) &&
              (knownContext.has(type) || type.startsWith(`plugin.${id}.`)),
          ),
        'Invalid native Context projection types',
      );
      contextTypes = permission.types;
    } else if (permission.name === 'network.https') {
      const {domains} = permission;
      check(
        Array.isArray(domains) &&
          domains.length >= 1 &&
          domains.length <= 8 &&
          unique(domains) &&
          domains.every(
            domain =>
              typeof domain === 'string' &&
              domain.length <= 253 &&
              /\.[a-z]{2,}$/.test(domain) &&
              !/\.(local|localhost)$/.test(domain) &&
              domain
                .split('.')
                .every(label =>
                  /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label),
                ),
          ),
        'Invalid native HTTPS domains',
      );
    } else if (permission.name === 'storage.local') {
      check(
        Array.isArray(permission.keys) &&
          permission.keys.length >= 1 &&
          permission.keys.length <= 16 &&
          unique(permission.keys) &&
          permission.keys.every(
            key => segment(key) && storageKeys.includes(key),
          ),
        'Native storage permission keys must be declared in storageKeys',
      );
    }
  }
  for (const key of storageKeys)
    check(
      permissionNames.has('storage.local') &&
        permissions
          .find(permission => permission.name === 'storage.local')
          .keys.includes(key),
      `Storage key ${key} lacks storage.local permission`,
    );
  const resolverIds = new Set();
  check(
    Array.isArray(resolvers) && resolvers.length <= 16,
    'Invalid resolvers',
  );
  for (const resolver of resolvers) {
    check(
      isObject(resolver) &&
        segment(resolver.id) &&
        recordUnique(resolverIds, resolver.id),
      `Invalid or duplicate resolver id: ${resolver?.id}`,
    );
    const list = (value, minimum) =>
      Array.isArray(value) &&
      value.length >= minimum &&
      value.length <= 8 &&
      unique(value) &&
      value.every(namespace);
    check(
      list(resolver.accepts, 1),
      `Invalid resolver accepts: ${resolver.id}`,
    );
    check(
      list(resolver.produces, 1) &&
        resolver.produces.every(type => type.startsWith(`plugin.${id}.`)),
      `Invalid resolver produces: ${resolver.id}`,
    );
    check(
      resolver.accepts.every(type => contextTypes.includes(type)),
      `Resolver ${resolver.id} requires context.read for every accepted type`,
    );
  }
  const commandIds = new Set();
  check(Array.isArray(commands) && commands.length <= 32, 'Invalid commands');
  let workspaces = 0;
  for (const item of commands) {
    check(
      isObject(item) &&
        segment(item.id) &&
        recordUnique(commandIds, item.id) &&
        segment(item.entrypoint),
      `Invalid native command: ${item?.id}`,
    );
    check(label(item.title, 200), `Invalid command title: ${item.id}`);
    validateLocalized(item.localizedTitles, 'command title');
    check(
      item.subtitle === null ||
        item.subtitle === undefined ||
        (typeof item.subtitle === 'string' && label(item.subtitle, 200)),
      `Invalid command subtitle: ${item.id}`,
    );
    check(
      item.icon === null ||
        item.icon === undefined ||
        (typeof item.icon === 'string' && label(item.icon, 64)),
      `Invalid command icon: ${item.id}`,
    );
    const accepts = item.accepts ?? [];
    check(
      Array.isArray(accepts) &&
        accepts.length <= 16 &&
        unique(accepts) &&
        accepts.every(type => namespace(type) && contextTypes.includes(type)),
      `Invalid command accepts: ${item.id}`,
    );
    check(
      !Object.hasOwn(item, 'allowEmpty') &&
        !Object.hasOwn(item, 'requireContext'),
      `Native command ${item.id} must use inputPolicy instead of allowEmpty/requireContext`,
    );
    check(
      nativeInputPolicies.has(item.inputPolicy),
      `Invalid command inputPolicy: ${item.id}`,
    );
    check(
      item.inputPolicy === 'none' ? accepts.length === 0 : accepts.length > 0,
      `Invalid command accepts for inputPolicy "${item.inputPolicy}": ${item.id}`,
    );
    check(
      Array.isArray(item.keywords ?? []) &&
        (item.keywords ?? []).length <= 16 &&
        unique(item.keywords ?? []) &&
        (item.keywords ?? []).every(keyword => label(keyword, 100)),
      `Invalid command keywords: ${item.id}`,
    );
    check(
      item.requireInputMatch !== true,
      `Native command ${item.id} must use typed Context requirements`,
    );
    if (item.runtime === 'workspace') {
      workspaces++;
      const page = item.page;
      check(isObject(page), `Workspace command ${item.id} requires page`);
      check(
        Array.isArray(page.modes) &&
          page.modes.length >= 1 &&
          page.modes.length <= 6,
        `Workspace ${item.id} requires 1..6 modes`,
      );
      const modeIds = new Set();
      for (const mode of page.modes)
        check(
          isObject(mode) &&
            segment(mode.id) &&
            recordUnique(modeIds, mode.id) &&
            label(mode.title, 100) &&
            typeof mode.prefix === 'string' &&
            Buffer.byteLength(mode.prefix) <= 64 &&
            !/[\p{Cc}\p{Cs}]/u.test(mode.prefix),
          `Invalid workspace mode: ${mode?.id}`,
        );
      for (const mode of page.modes)
        validateLocalized(mode.localizedTitles, 'workspace mode title');
      const actions = page.actions ?? [];
      check(
        Array.isArray(actions) && actions.length <= 16,
        `Invalid workspace actions: ${item.id}`,
      );
      const actionIds = new Set();
      let copyResult = 0;
      for (const action of actions) {
        check(
          isObject(action) &&
            segment(action.id) &&
            recordUnique(actionIds, action.id) &&
            label(action.title, 100) &&
            ['plugin', 'copyResult'].includes(action.kind) &&
            (action.icon === null ||
              action.icon === undefined ||
              (typeof action.icon === 'string' && label(action.icon, 64))) &&
            (action.shortcut === null ||
              action.shortcut === undefined ||
              (typeof action.shortcut === 'string' &&
                label(action.shortcut, 64))),
          `Invalid workspace action: ${action?.id}`,
        );
        validateLocalized(action.localizedTitles, 'workspace action title');
        if (action.kind === 'copyResult') copyResult++;
      }
      check(copyResult <= 1, 'Workspace declares multiple copyResult actions');
      check(
        Number.isInteger(page.debounceMs ?? 300) &&
          (page.debounceMs ?? 300) >= 0 &&
          (page.debounceMs ?? 300) <= 5000,
        `Invalid workspace debounce: ${item.id}`,
      );
    } else {
      check(
        item.runtime === 'background' &&
          (item.page === null || item.page === undefined),
        `Invalid background command: ${item.id}`,
      );
    }
  }
  check(workspaces <= 1, 'A native plugin may declare at most one workspace');
  check(
    commands.length > 0 || resolvers.length > 0,
    'Expected at least one native command or resolver',
  );
}
