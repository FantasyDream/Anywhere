export type NativeJsonValue =
  | null
  | boolean
  | number
  | string
  | NativeJsonValue[]
  | {[key: string]: NativeJsonValue};

export type NativeSelectionDirection = 'forward' | 'backward' | 'none';
export type NativeTokenKind = 'key' | 'string' | 'number' | 'boolean' | 'null';
export type NativeDiagnosticTarget = 'input' | 'formula' | 'general';

export interface TextHandle {
  readonly id: string;
  readonly generation: number;
  readonly bytes: number;
}

export interface NativeSelection {
  readonly start: number;
  readonly end: number;
  readonly direction: NativeSelectionDirection;
}

export interface NativeHighlightSpan {
  readonly start: number;
  readonly end: number;
  readonly kind: NativeTokenKind;
}

export interface NativeDiagnostic {
  readonly target: NativeDiagnosticTarget;
  readonly code: string;
  readonly message: string;
  readonly line?: number;
  readonly column?: number;
}

export interface NativeContext {
  readonly typeId?: string;
  readonly value?: NativeJsonValue;
  readonly text?: TextHandle;
}

export interface NativeDocument {
  readonly source?: TextHandle;
  readonly mode?: string;
  readonly formula?: string;
  readonly indentation?: number;
}

export interface NativePasteReply {
  readonly replacement?: TextHandle;
  readonly consumed: boolean;
}

export interface NativeComputeRequest {
  readonly source: TextHandle;
  readonly mode: string;
  readonly formula: string;
  readonly indentation: number;
  readonly selection: NativeSelection;
  readonly sourceFormatted?: boolean;
}

export type NativeCalloutTone = 'info' | 'success' | 'warning' | 'error';

export interface NativeMetricItem {
  readonly label: string;
  readonly value: string;
  readonly detail?: string;
}

export interface NativeKeyValueItem {
  readonly label: string;
  readonly value: string;
}

export type NativeBlock =
  | {
      readonly type: 'metrics';
      readonly title?: string;
      readonly items: readonly NativeMetricItem[];
    }
  | {
      readonly type: 'key_value';
      readonly title?: string;
      readonly items: readonly NativeKeyValueItem[];
    }
  | {
      readonly type: 'table';
      readonly title?: string;
      readonly columns: readonly string[];
      readonly rows: readonly (readonly string[])[];
    }
  | {
      readonly type: 'callout';
      readonly tone: NativeCalloutTone;
      readonly title?: string;
      readonly message: string;
    }
  | {
      readonly type: 'badges';
      readonly title?: string;
      readonly items: readonly string[];
    }
  | {
      readonly type: 'text';
      readonly title?: string;
      readonly content: string;
      readonly monospace?: boolean;
    };

export interface NativeComputeReply {
  readonly formatted?: TextHandle;
  readonly selection?: NativeSelection;
  readonly output?: TextHandle;
  readonly count?: number;
  readonly spans?: readonly NativeHighlightSpan[];
  readonly outputSpans?: readonly NativeHighlightSpan[];
  readonly diagnostics?: readonly NativeDiagnostic[];
  readonly blocks?: readonly NativeBlock[];
}

export interface NativeActionResult {
  readonly copied?: TextHandle;
  readonly message?: string;
}

export interface NativeCommandResult {
  readonly copied?: TextHandle;
  readonly message?: string;
}

export interface NativeDerivedContext {
  readonly typeId: string;
  readonly value: NativeJsonValue;
}

type NativeWorkspaceEventFields = {
  readonly commandId?: string;
  readonly context?: NativeContext;
  readonly mode?: string;
  readonly formula?: string;
  readonly indentation?: number;
  readonly selection?: NativeSelection;
};

export type NativeEvent =
  | {
      readonly event: 'resolve';
      readonly requestId: string;
      readonly resolverId?: string;
      readonly input: NativeContext;
    }
  | ({
      readonly event: 'open' | 'contextChanged';
      readonly requestId: string;
    } & NativeWorkspaceEventFields)
  | ({
      readonly event: 'paste';
      readonly requestId: string;
      readonly source: TextHandle;
      readonly selection: NativeSelection;
      readonly wholeDocument: boolean;
    } & Pick<NativeWorkspaceEventFields, 'commandId'>)
  | ({
      readonly event: 'compute';
      readonly requestId: string;
      readonly request: NativeComputeRequest;
    } & Pick<NativeWorkspaceEventFields, 'commandId'>)
  | ({
      readonly event: 'action';
      readonly requestId: string;
      readonly actionId: string;
      readonly contentVersion: number;
      readonly source: TextHandle;
      readonly mode: string;
      readonly formula: string;
      readonly indentation: number;
      readonly selection: NativeSelection;
      readonly formatted?: TextHandle;
      readonly output?: TextHandle;
    } & Pick<NativeWorkspaceEventFields, 'commandId'>)
  | {
      readonly event: 'command';
      readonly requestId: string;
      readonly commandId: string;
      readonly input: NativeContext;
    }
  | {readonly event: 'dispose'};

export type NativeResponse =
  | {
      readonly response: 'resolve';
      readonly requestId: string;
      readonly result: NativeDerivedContext[];
    }
  | {
      readonly response: 'open' | 'contextChanged';
      readonly requestId: string;
      readonly result: NativeDocument;
    }
  | {
      readonly response: 'paste';
      readonly requestId: string;
      readonly result: NativePasteReply;
    }
  | {
      readonly response: 'compute';
      readonly requestId: string;
      readonly result: NativeComputeReply;
    }
  | {
      readonly response: 'action';
      readonly requestId: string;
      readonly result: NativeActionResult;
    }
  | {
      readonly response: 'command';
      readonly requestId: string;
      readonly result: NativeCommandResult;
    };

declare const __anywhereNativeRead: (handleJson: string) => string;
declare const __anywhereNativeWrite: (text: string) => unknown;
declare const __anywhereNativeCall: (method: string, params: string) => unknown;

export class NativeBridgeError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = 'NativeBridgeError';
    this.code = code;
  }
}

function bridgeError(error: unknown): never {
  if (error instanceof NativeBridgeError) throw error;
  if (error && typeof error === 'object') {
    const record = error as {code?: unknown; message?: unknown};
    if (typeof record.code === 'string') {
      throw new NativeBridgeError(
        record.code,
        typeof record.message === 'string' ? record.message : record.code,
      );
    }
    if (typeof record.message === 'string') {
      // QuickJS throws host codes as Error.message, without a code field.
      const code =
        /^(PERMISSION_DENIED|INVALID_REQUEST|INVALID_HANDLE|TOO_LARGE|CANCELLED|QUOTA_EXCEEDED|STORAGE_UNAVAILABLE)$/.test(
          record.message,
        )
          ? record.message
          : 'HOST_FAILURE';
      throw new NativeBridgeError(code, record.message);
    }
  }
  throw new NativeBridgeError(
    'HOST_FAILURE',
    typeof error === 'string' ? error : 'The native host call failed.',
  );
}

function decodeEnvelope(
  raw: unknown,
  operation: string,
): Record<string, unknown> {
  let value = raw;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value) as unknown;
    } catch {
      throw new NativeBridgeError(
        'INVALID_RESPONSE',
        `${operation} returned invalid JSON.`,
      );
    }
  }
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw new NativeBridgeError(
      'INVALID_RESPONSE',
      `${operation} returned an invalid envelope.`,
    );
  }
  const record = value as Record<string, unknown>;
  if (
    Object.hasOwn(record, 'error') &&
    record.error !== null &&
    record.error !== undefined
  )
    bridgeError(record.error);
  return record;
}

function normalizeHandle(value: unknown): TextHandle {
  if (!value || typeof value !== 'object' || Array.isArray(value))
    throw new NativeBridgeError(
      'INVALID_RESPONSE',
      'The host returned an invalid text handle.',
    );
  const handle = value as Partial<TextHandle>;
  if (
    typeof handle.id !== 'string' ||
    !handle.id ||
    !Number.isSafeInteger(handle.generation) ||
    !Number.isSafeInteger(handle.bytes)
  )
    throw new NativeBridgeError(
      'INVALID_RESPONSE',
      'The host returned an invalid text handle.',
    );
  return {
    id: handle.id,
    generation: handle.generation as number,
    bytes: handle.bytes as number,
  };
}

export function readText(handle: TextHandle): string {
  let raw: unknown;
  try {
    if (typeof __anywhereNativeRead !== 'function')
      throw new NativeBridgeError(
        'HOST_UNAVAILABLE',
        'The native text reader is unavailable.',
      );
    raw = __anywhereNativeRead(JSON.stringify(handle));
  } catch (error) {
    bridgeError(error);
  }
  if (typeof raw === 'string') return raw;
  const record = decodeEnvelope(raw, 'readText');
  if (typeof record.value === 'string') return record.value;
  throw new NativeBridgeError(
    'INVALID_RESPONSE',
    'readText must return text or a string value envelope.',
  );
}

export function writeText(text: string): TextHandle {
  if (typeof text !== 'string')
    throw new NativeBridgeError('INVALID_REQUEST', 'writeText requires text.');
  let raw: unknown;
  try {
    if (typeof __anywhereNativeWrite !== 'function')
      throw new NativeBridgeError(
        'HOST_UNAVAILABLE',
        'The native text writer is unavailable.',
      );
    raw = __anywhereNativeWrite(text);
  } catch (error) {
    bridgeError(error);
  }
  if (raw && typeof raw === 'object' && !Array.isArray(raw)) {
    const record = raw as Record<string, unknown>;
    if (
      Object.hasOwn(record, 'error') &&
      record.error !== null &&
      record.error !== undefined
    )
      bridgeError(record.error);
    if (Object.hasOwn(record, 'value')) return normalizeHandle(record.value);
    return normalizeHandle(record);
  }
  let envelope: Record<string, unknown>;
  try {
    envelope = decodeEnvelope(raw, 'writeText');
  } catch (error) {
    bridgeError(error);
  }
  if (Object.hasOwn(envelope, 'value')) return normalizeHandle(envelope.value);
  return normalizeHandle(envelope);
}

export async function readStorage<T>(key: string): Promise<T> {
  return hostCall('storage.get', {key}) as Promise<T>;
}

/** Only plugin actions and explicit background commands may persist settings. */
export async function writeStorage(
  key: string,
  value: NativeJsonValue,
): Promise<void> {
  await hostCall('storage.set', {key, value});
}

export async function removeStorage(key: string): Promise<void> {
  await hostCall('storage.remove', {key});
}

export type HttpsRequest = {
  url: string;
  authorization?: string;
} & ({method: 'GET'; body?: never} | {method: 'POST'; body: string});

export interface HttpsResponse {
  readonly status: number;
  readonly body: string;
}

/** Start several requests before waiting. Tasks expire when this event ends. */
export async function startHttps(request: HttpsRequest) {
  const id = await hostCall('https.start', request);
  return {
    async wait(): Promise<HttpsResponse> {
      return (await hostCall('https.wait', id)) as HttpsResponse;
    },
    async cancel(): Promise<void> {
      await hostCall('https.cancel', id);
    },
  };
}

export async function requestHttps(
  request: HttpsRequest,
): Promise<HttpsResponse> {
  const task = await startHttps(request);
  return task.wait();
}

async function hostCall(
  method:
    | 'storage.get'
    | 'storage.set'
    | 'storage.remove'
    | 'https.start'
    | 'https.wait'
    | 'https.cancel',
  params: unknown,
): Promise<unknown> {
  let raw: unknown;
  try {
    if (typeof __anywhereNativeCall !== 'function')
      throw new NativeBridgeError(
        'HOST_UNAVAILABLE',
        'The native host bridge is unavailable.',
      );
    raw = await Promise.resolve(
      __anywhereNativeCall(method, JSON.stringify(params)),
    );
  } catch (error) {
    bridgeError(error);
  }
  if (raw && typeof raw === 'object' && !Array.isArray(raw)) {
    const record = raw as Record<string, unknown>;
    if (
      Object.hasOwn(record, 'error') &&
      record.error !== null &&
      record.error !== undefined
    )
      bridgeError(record.error);
    if (Object.hasOwn(record, 'value')) return record.value;
  }
  if (typeof raw === 'string') {
    try {
      return JSON.parse(raw);
    } catch {
      return raw;
    }
  }
  return raw;
}

export type NativePermissionName =
  'context.read' | 'clipboard.writeText' | 'storage.local' | 'network.https';
export type NativeInputPolicy = 'none' | 'optional' | 'required';

export interface NativeModeDefinition {
  readonly id: string;
  readonly title: string;
  readonly localizedTitles?: Readonly<Record<string, string>>;
  readonly prefix: string;
}

export interface NativeWorkspaceAction {
  readonly id: string;
  readonly title: string;
  readonly localizedTitles?: Readonly<Record<string, string>>;
  readonly icon?: string;
  readonly shortcut?: string;
  readonly kind: 'plugin' | 'copyResult';
}

export interface NativeWorkspaceConfig {
  readonly title: string;
  readonly localizedTitles?: Readonly<Record<string, string>>;
  readonly keywords?: readonly string[];
  readonly accepts?: string | readonly string[];
  readonly inputPolicy: NativeInputPolicy;
  readonly modes?: readonly NativeModeDefinition[];
  readonly actions?: readonly NativeWorkspaceAction[];
  readonly debounceMs?: number;
  readonly onOpen?: (
    event: NativeEvent,
  ) => NativeDocument | void | Promise<NativeDocument | void>;
  readonly onPaste?: (
    event: NativeEvent,
  ) => NativePasteReply | Promise<NativePasteReply>;
  readonly onCompute?: (
    event: NativeEvent,
  ) => NativeComputeReply | Promise<NativeComputeReply>;
  readonly onAction?: (
    event: NativeEvent,
  ) => NativeActionResult | Promise<NativeActionResult>;
}

export interface NativeCommandConfig {
  readonly title: string;
  readonly localizedTitles?: Readonly<Record<string, string>>;
  readonly subtitle?: string;
  readonly icon?: string;
  readonly keywords?: readonly string[];
  readonly accepts?: string | readonly string[];
  readonly inputPolicy: NativeInputPolicy;
  readonly handler: (
    input: NativeContext,
  ) => NativeCommandResult | Promise<NativeCommandResult>;
}

export interface NativeResolverDeclaration {
  readonly id: string;
  readonly accepts: string[];
  readonly produces: string[];
  readonly handler: (
    input: NativeContext,
  ) => NativeDerivedContext[] | Promise<NativeDerivedContext[]>;
}

export interface NativeWorkspaceDeclaration {
  readonly kind: 'workspace';
  readonly id: string;
  readonly workspace: true;
  readonly runtime: 'workspace';
  readonly config: NativeWorkspaceConfig & {
    readonly localizedTitles: Readonly<Record<string, string>>;
    readonly keywords: string[];
    readonly accepts: string[];
    readonly inputPolicy: NativeInputPolicy;
    readonly modes: NativeModeDefinition[];
    readonly actions: NativeWorkspaceAction[];
    readonly debounceMs: number;
  };
}

export interface NativeCommandDeclaration {
  readonly kind: 'command';
  readonly id: string;
  readonly command: true;
  readonly runtime: 'background';
  readonly config: Omit<NativeCommandConfig, 'accepts' | 'keywords'> & {
    readonly localizedTitles: Readonly<Record<string, string>>;
    readonly keywords: string[];
    readonly accepts: string[];
    readonly inputPolicy: NativeInputPolicy;
  };
}

function stringList(value: string | readonly string[] | undefined): string[] {
  if (value === undefined) return [];
  return typeof value === 'string' ? [value] : [...value];
}

function localized(
  value: Readonly<Record<string, string>> | undefined,
): Record<string, string> {
  return value ? {...value} : {};
}

export function resolver(
  id: string,
  accepts: string | readonly string[],
  produces: string | readonly string[],
  handler: NativeResolverDeclaration['handler'],
): NativeResolverDeclaration {
  return {
    id,
    accepts: stringList(accepts),
    produces: stringList(produces),
    handler,
  };
}

export function workspace(
  id: string,
  config: NativeWorkspaceConfig,
): NativeWorkspaceDeclaration {
  return {
    kind: 'workspace',
    id,
    workspace: true,
    runtime: 'workspace',
    config: {
      ...config,
      localizedTitles: localized(config.localizedTitles),
      keywords: [...(config.keywords ?? [])],
      accepts: stringList(config.accepts),
      inputPolicy: config.inputPolicy,
      modes: (config.modes ?? []).map(mode => ({
        ...mode,
        localizedTitles: localized(mode.localizedTitles),
      })),
      actions: (config.actions ?? []).map(action => ({
        ...action,
        localizedTitles: localized(action.localizedTitles),
      })),
      debounceMs: config.debounceMs ?? 300,
    },
  };
}

export function command(
  id: string,
  config: NativeCommandConfig,
): NativeCommandDeclaration {
  const accepts = stringList(config.accepts);
  const {keywords = [], ...rest} = config;
  delete rest.accepts;
  return {
    kind: 'command',
    id,
    command: true,
    runtime: 'background',
    config: {
      ...rest,
      localizedTitles: localized(config.localizedTitles),
      keywords: [...keywords],
      accepts,
      inputPolicy: config.inputPolicy,
    },
  };
}

export interface NativePluginOptions {
  readonly id: string;
  readonly name: string;
  readonly permissions: readonly NativePermissionName[];
  readonly contextTypes?: readonly string[];
  readonly networkDomains?: readonly string[];
  readonly storageKeys?: readonly string[];
  readonly resolvers?: readonly NativeResolverDeclaration[];
  readonly commands?: readonly (
    NativeWorkspaceDeclaration | NativeCommandDeclaration
  )[];
}

export interface NativePlugin {
  readonly id: string;
  readonly name: string;
  readonly permissions: readonly NativePermissionName[];
  readonly contextTypes: readonly string[];
  readonly networkDomains: readonly string[];
  readonly storageKeys: readonly string[];
  readonly resolvers: readonly NativeResolverDeclaration[];
  readonly commands: readonly (
    NativeWorkspaceDeclaration | NativeCommandDeclaration
  )[];
  readonly __anywhereDispatch: (event: NativeEvent) => Promise<unknown>;
}

function requiredHandler<T>(
  handler: T | undefined,
  name: string,
  id: string,
): T {
  if (typeof handler !== 'function')
    throw new Error(`Workspace "${id}" has no ${name} handler.`);
  return handler;
}

export function definePlugin(options: NativePluginOptions): NativePlugin {
  const resolvers = [...(options.resolvers ?? [])];
  const commands = [...(options.commands ?? [])];
  const resolverById = new Map(
    resolvers.map(resolver => [resolver.id, resolver]),
  );
  const commandById = new Map(commands.map(command => [command.id, command]));
  const workspaces = commands.filter(
    (command): command is NativeWorkspaceDeclaration =>
      command.runtime === 'workspace',
  );

  function workspaceFor(event: {
    readonly commandId?: string;
  }): NativeWorkspaceDeclaration {
    if (event.commandId !== undefined) {
      const selected = commandById.get(event.commandId);
      if (!selected || selected.runtime !== 'workspace')
        throw new Error(`Unknown workspace command "${event.commandId}".`);
      return selected;
    }
    if (workspaces.length === 1) return workspaces[0]!;
    if (workspaces.length === 0)
      throw new Error('The plugin declares no workspace command.');
    throw new Error('Workspace event is missing commandId.');
  }

  function resolverFor(event: Extract<NativeEvent, {event: 'resolve'}>): {
    readonly handler: NativeResolverDeclaration['handler'];
  } {
    if (event.resolverId !== undefined) {
      const selected = resolverById.get(event.resolverId);
      if (!selected) throw new Error(`Unknown resolver "${event.resolverId}".`);
      return selected;
    }
    if (resolvers.length === 1) return resolvers[0]!;
    const candidates = resolvers.filter(
      resolver =>
        event.input.typeId === undefined ||
        resolver.accepts.includes(event.input.typeId),
    );
    if (candidates.length === 1) return candidates[0]!;
    throw new Error('Resolve event is missing resolverId.');
  }

  const __anywhereDispatch = async (event: NativeEvent): Promise<unknown> => {
    switch (event.event) {
      case 'resolve': {
        const selected = resolverFor(event);
        const result = await selected.handler(event.input);
        if (!Array.isArray(result) || result.length > 16)
          throw new Error('Resolver must return an array of 0 to 16 contexts.');
        return {
          response: 'resolve',
          requestId: event.requestId,
          result,
        } satisfies NativeResponse;
      }
      case 'open':
      case 'contextChanged': {
        const selected = workspaceFor(event);
        const handler = requiredHandler(
          selected.config.onOpen,
          'onOpen',
          selected.id,
        );
        return {
          response: event.event,
          requestId: event.requestId,
          result: (await handler(event)) ?? {},
        } satisfies NativeResponse;
      }
      case 'paste': {
        const selected = workspaceFor(event);
        const handler = requiredHandler(
          selected.config.onPaste,
          'onPaste',
          selected.id,
        );
        return {
          response: 'paste',
          requestId: event.requestId,
          result: await handler(event),
        } satisfies NativeResponse;
      }
      case 'compute': {
        const selected = workspaceFor(event);
        const handler = requiredHandler(
          selected.config.onCompute,
          'onCompute',
          selected.id,
        );
        return {
          response: 'compute',
          requestId: event.requestId,
          result: await handler(event),
        } satisfies NativeResponse;
      }
      case 'action': {
        const selected = workspaceFor(event);
        const handler = requiredHandler(
          selected.config.onAction,
          'onAction',
          selected.id,
        );
        return {
          response: 'action',
          requestId: event.requestId,
          result: await handler(event),
        } satisfies NativeResponse;
      }
      case 'command': {
        const selected = commandById.get(event.commandId);
        if (!selected || selected.runtime !== 'background')
          throw new Error(`Unknown command "${event.commandId}".`);
        return {
          response: 'command',
          requestId: event.requestId,
          result: await selected.config.handler(event.input),
        } satisfies NativeResponse;
      }
      case 'dispose':
        return undefined;
      default:
        throw new Error(
          `Unknown native event "${String((event as {event?: unknown}).event)}".`,
        );
    }
  };

  return {
    id: options.id,
    name: options.name,
    permissions: [...options.permissions],
    contextTypes: [...(options.contextTypes ?? [])],
    networkDomains: [...(options.networkDomains ?? [])],
    storageKeys: [...(options.storageKeys ?? [])],
    resolvers,
    commands,
    __anywhereDispatch,
  };
}
