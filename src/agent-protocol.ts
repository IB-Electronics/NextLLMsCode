export type ReadAction = { type: 'read'; path: string; reason: string; start?: number; end?: number };
export type SearchAction = { type: 'search'; path?: string; query: string };
export type EditAction = { type: 'edit'; path: string; start?: number; end?: number; find: string; replacement: string };
export type RunAction = { type: 'run'; program: string; args: string[]; reason: string };
export type PatchAction = { type: 'patch'; path: string; patch: string };
export type FileAction = { type: 'file'; path: string; content: string };
export type StepItem = { title: string; status: 'done' | 'in_progress' | 'pending' };
export type StepsAction = { type: 'steps'; items: StepItem[] };
export type SubagentTask = { title: string; task: string };
export type DelegateAction = { type: 'delegate'; tasks: SubagentTask[] };
export type AgentAction = DelegateAction | ReadAction | SearchAction | EditAction | RunAction | PatchAction | FileAction | StepsAction;
export type ParsedAgentReply = { visible: string; actions: AgentAction[]; errors: string[] };

export function isReadOnlyAgentAction(action: AgentAction): action is ReadAction | SearchAction | StepsAction {
  return action.type === 'read' || action.type === 'search' || action.type === 'steps';
}

const sensitiveSuffixes = ['.pem', '.key', '.p12', '.pfx', '.kdbx', '.sqlite', '.sqlite3', '.db', '.jks', '.keystore', '.ppk', '.tfstate', '.tfstate.backup', '.env'];
const sensitiveNames = new Set(['.git', '.ssh', '.aws', '.kube', '.azure', '.config', '.vscode', '.npmrc', '.pypirc', '.netrc', '.git-credentials', '.docker', '.gnupg', '.password-store', '.pgpass', '.my.cnf', 'secretsmanager', 'node_modules', 'target']);
const specialNames = new Set(['con', 'prn', 'aux', 'nul', ...Array.from({ length: 9 }, (_, i) => `com${i + 1}`), ...Array.from({ length: 9 }, (_, i) => `lpt${i + 1}`)]);

export function isSafeAgentPath(path: string): boolean {
  if (!path || path.length > 240 || path.startsWith('/') || path.includes('\\') || path.includes(':') || /[\0-\x1f\x7f]/.test(path)) return false;
  const segments = path.split('/');
  if (segments.length > 16) return false;
  if (segments[0]?.startsWith('@')) {
    if (!/^@\d+$/.test(segments[0])) return false;
    segments.shift();
  }
  return segments.length > 0 && segments.every(segment => {
    const lower = segment.toLocaleLowerCase();
    const stem = lower.split('.')[0];
    return !!segment && segment !== '.' && segment !== '..' && segment.length <= 255
      && !segment.endsWith('.') && !segment.endsWith(' ')
      && !specialNames.has(stem)
      && !lower.startsWith('.env')
      && !sensitiveNames.has(lower)
      && !sensitiveSuffixes.some(suffix => lower.endsWith(suffix))
      && !/^(?:id_rsa|id_ed25519|id_ecdsa|id_dsa)/.test(lower)
      && !/(?:private[-_]key|prod-db)/.test(lower)
      && !lower.split(/[^a-z0-9]/).some(part => part.startsWith('secret') || /^(?:credentials?|passwords?)$/.test(part));
  });
}

function parseJsonAction(payload: string, marker: 'search' | 'read' | 'edit' | 'run' | 'steps' | 'delegate'): AgentAction {
  const value: unknown = JSON.parse(payload);
  if (marker === 'delegate') {
    if (!Array.isArray(value) || value.length < 1 || value.length > 3) {
      throw new Error('Unteragenten brauchen eine Liste mit ein bis drei Aufgaben.');
    }
    const tasks = value.map(entry => {
      const title = typeof entry?.title === 'string' ? entry.title.trim() : '';
      const task = typeof entry?.task === 'string' ? entry.task.trim() : '';
      if (!title || title.length > 100 || !task || task.length > 1600) {
        throw new Error('Ungültiger Titel oder Auftrag für einen Unteragenten.');
      }
      return { title, task };
    });
    if (new Set(tasks.map(entry => entry.task.toLowerCase())).size !== tasks.length) {
      throw new Error('Jeder Unteragent braucht eine eigene Aufgabe.');
    }
    return { type: 'delegate', tasks };
  }
  if (marker === 'steps') {
    const rawItems = Array.isArray(value)
      ? value
      : (value && typeof value === 'object' && Array.isArray((value as Record<string, unknown>).items)
        ? (value as Record<string, unknown>).items as unknown[]
        : null);
    if (!rawItems) throw new Error(':::steps erwartet ein JSON-Array mit Aufgaben.');
    const items: StepItem[] = rawItems.slice(0, 6).flatMap(entry => {
      if (!entry || typeof entry !== 'object') return [];
      const rec = entry as Record<string, unknown>;
      const title = typeof rec.title === 'string' ? rec.title.trim() : '';
      if (!title) return [];
      const rawStatus = typeof rec.status === 'string' ? rec.status.trim() : 'pending';
      const status: StepItem['status'] = rawStatus === 'done' || rawStatus === 'in_progress' ? rawStatus : 'pending';
      return [{ title: title.slice(0, 120), status }];
    });
    if (!items.length) throw new Error(':::steps enthält keine gültigen Aufgaben.');
    return { type: 'steps', items };
  }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Die Agentenaktion enthält kein gültiges JSON-Objekt.');
  const record = value as Record<string, unknown>;
  const path = typeof record.path === 'string' ? record.path : (typeof record.file_path === 'string' ? record.file_path : '');
  if (marker === 'search') {
    const rawQuery = typeof record.query === 'string' ? record.query : (typeof record.pattern === 'string' ? record.pattern : '');
    const query = rawQuery.trim();
    if (query.length < 2 || query.length > 120 || (record.path !== undefined && !isSafeAgentPath(path))) {
      throw new Error('Ungültiger Suchbegriff oder Dateipfad.');
    }
    return { type: 'search', query, ...(path ? { path } : {}) };
  }
  const { start, end } = record;
  const hasRange = start !== undefined || end !== undefined;
  const validRange = typeof start === 'number' && typeof end === 'number'
    && Number.isSafeInteger(start) && Number.isSafeInteger(end) && start >= 1 && end >= start && end - start < 600;
  if (marker === 'edit') {
    const find = typeof record.find === 'string' ? record.find : record.old_string;
    const replacement = typeof record.replacement === 'string' ? record.replacement : record.new_string;
    if (!isSafeAgentPath(path) || (hasRange && !validRange) || typeof find !== 'string' || !find.trim()
      || typeof replacement !== 'string' || find.length > 128_000 || replacement.length > 128_000 || find === replacement) {
      throw new Error('Die Textersetzung braucht einen gültigen Dateipfad sowie exakten alten und neuen Text.');
    }
    return {
      type: 'edit',
      path,
      ...(hasRange ? { start: start as number, end: end as number } : {}),
      find,
      replacement,
    };
  }
  const rawReason = typeof record.reason === 'string' ? record.reason.trim() : '';
  const reason = (rawReason || (marker === 'read' ? 'Datei lesen' : 'Befehl ausführen')).slice(0, 300);
  if (marker === 'read') {
    if (!isSafeAgentPath(path)) throw new Error('Der angeforderte Dateipfad ist nicht freigegeben.');
    if (!hasRange) return { type: 'read', path, reason };
    if (!validRange) throw new Error('Wähle einen gültigen Ausschnitt mit höchstens 600 Zeilen.');
    return { type: 'read', path, reason, start: start as number, end: end as number };
  }
  const program = typeof record.program === 'string' ? record.program : '';
  const args = record.args === undefined ? [] : record.args;
  if (!/^[A-Za-z0-9_.-]{1,64}$/.test(program) || !Array.isArray(args) || args.length > 32
    || args.some(arg => typeof arg !== 'string' || arg.length > 16_000 || /[\0-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(arg))) {
    throw new Error('Der angeforderte lokale Befehl ist ungültig.');
  }
  const executableName = program.toLocaleLowerCase().replace(/\.exe$/, '');
  if (['cmd', 'powershell', 'pwsh', 'wscript', 'cscript', 'mshta', 'rundll32', 'regsvr32', 'sh', 'bash'].includes(executableName)) {
    throw new Error('Shell-Programme und Skript-Hosts werden nicht ausgeführt.');
  }
  return { type: 'run', program, args: args as string[], reason };
}

export function parseAgentReply(source: string): ParsedAgentReply {
  const lines = source.split('\n');
  const visible: string[] = [];
  const actions: AgentAction[] = [];
  const errors: string[] = [];
  let fence: { char: string; length: number } | null = null;
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    let trimmed = line.trim();
    const fenceMatch = line.match(/^ {0,3}(`{3,}|~{3,})/);
    if (fence) {
      const close = line.match(/^ {0,3}(`+|~+)\s*$/);
      if (close && close[1][0] === fence.char && close[1].length >= fence.length) fence = null;
      visible.push(line);
      continue;
    }
    if (fenceMatch) {
      fence = { char: fenceMatch[1][0], length: fenceMatch[1].length };
      visible.push(line);
      continue;
    }
    // A model can append the file marker directly to the last prose line.
    // Reserve only file headers here, so ordinary inline mentions remain text.
    const inlineFile = trimmed.match(/^(.+?)(:::file(?:\s+(?:name|path)\s*=[^`]*)?)$/);
    if (inlineFile && !inlineFile[1].endsWith('`')) {
      visible.push(inlineFile[1].trimEnd());
      trimmed = inlineFile[2];
    }
    if (trimmed === ':::file' && /^\s*(?:name|path)\s*=/.test(lines[index + 1] || '')) {
      trimmed += ' ' + lines[++index].trim();
    }
    const jsonAction = trimmed.match(/^:::(search|read|edit|run|steps|delegate)(?:\s|$)/)?.[1] as 'search' | 'read' | 'edit' | 'run' | 'steps' | 'delegate' | undefined;
    const actionStart = jsonAction || /^:::(?:patch|file)(?:\s|$)/.test(trimmed);
    if (!actionStart) {
      visible.push(line);
      continue;
    }
    const startLine = index;
    if (jsonAction) {
      const inlinePayload = trimmed.slice(`:::${jsonAction}`.length).trim().replace(/\s*:::\s*$/, '').trim();
      if (inlinePayload.startsWith('{') || inlinePayload.startsWith('[')) {
        let isCompleteJson = false;
        try {
          JSON.parse(inlinePayload);
          isCompleteJson = true;
        } catch {
          // Incomplete JSON; fall through to multi-line block handling.
        }
        if (isCompleteJson) {
          if (lines[index + 1]?.trim() === ':::') index++;
          try {
            actions.push(parseJsonAction(inlinePayload, jsonAction));
          } catch (error) {
            errors.push(error instanceof Error ? error.message : 'Ungültige Agentenaktion.');
          }
          continue;
        }
      }
    }
    const closeIndex = lines.findIndex((candidate, candidateIndex) => candidateIndex > index && candidate.trim() === ':::');
    const block = closeIndex < 0 ? [] : lines.slice(index + 1, closeIndex);
    if (closeIndex >= 0) index = closeIndex;
    try {
      if (closeIndex < 0) throw new Error('Der Aktionsblock wurde nicht geschlossen.');
      if (jsonAction) {
        const inlinePayload = trimmed.slice(`:::${jsonAction}`.length).trim().replace(/\s*:::\s*$/, '').trim();
        const blockPayload = block.join('\n').trim();
        const payload = inlinePayload && blockPayload
          ? `${inlinePayload}\n${blockPayload}`
          : (inlinePayload || blockPayload);
        if (!payload) throw new Error('Die Agentenaktion enthält kein JSON.');
        actions.push(parseJsonAction(payload, jsonAction));
      }
      else {
        const kind = trimmed.startsWith(':::patch') ? 'patch' : 'file';
        const match = trimmed.match(/^:::(patch|file)\s+(?:name|path)\s*=\s*(?:"([^"\r\n]+)"|'([^'\r\n]+)')\s*$/);
        if (!match) throw new Error('Dateiaktion mit ungültigem Namen.');
        const path = match[2] || match[3];
        if (!isSafeAgentPath(path)) throw new Error('Der angeforderte Dateipfad ist nicht freigegeben.');
        actions.push(kind === 'patch'
          ? { type: 'patch', path, patch: block.join('\n') }
          : { type: 'file', path, content: block.join('\n') });
      }
    } catch (error) {
      errors.push(error instanceof Error ? error.message : 'Ungültige Agentenaktion.');
    }
    if (startLine === index && closeIndex < 0) {
      // An unfinished protocol block stays hidden while the model is streaming.
      break;
    }
  }
  const toolLabels: Record<string, string> = {
    file: 'Datei anlegen', edit: 'Datei bearbeiten', read: 'Datei lesen',
    search: 'Dateien durchsuchen', run: 'Befehl ausführen', patch: 'Änderung anwenden', steps: 'Aufgabenliste', delegate: 'Aufgaben verteilen',
  };
  let visibleFence: { char: string; length: number } | undefined;
  const visibleText = visible.map(line => {
    const marker = line.match(/^ {0,3}(`{3,}|~{3,})/);
    if (marker) {
      if (!visibleFence) visibleFence = { char: marker[1][0], length: marker[1].length };
      else if (marker[1][0] === visibleFence.char && marker[1].length >= visibleFence.length && /^ {0,3}(?:`+|~+)\s*$/.test(line)) visibleFence = undefined;
      return line;
    }
    if (visibleFence) return line;
    // Keep literal examples in inline code intact while hiding protocol jargon in prose.
    return line.replace(/[ \t]+(?:mit|via)\s+`:::(?:file|edit|read|search|run|patch|steps|delegate)`(?![\w:])/gi, '')
      .split(/(`+[^`]*`+)/g).map((part, index) => index % 2 ? part : part
      .replace(/[ \t]+(?:mit|via)\s+:::(?:file|edit|read|search|run|patch|steps|delegate)(?![\w:])/gi, '')
      .replace(/:::(file|edit|read|search|run|patch|steps|delegate)(?![\w:])/gi, (_, tool: string) => toolLabels[tool.toLowerCase()])).join('');
  }).join('\n').trim();
  if (actions.length > 16) {
    errors.push('Zu viele Aktionen in einem Schritt (maximal 16).');
    return { visible: visibleText, actions: actions.slice(0, 16), errors };
  }
  return { visible: visibleText, actions, errors };
}
