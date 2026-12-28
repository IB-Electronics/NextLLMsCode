import { invoke } from '@tauri-apps/api/core';
import { parseAgentReply, type SubagentTask } from './agent-protocol';

export type SubagentResult = {
  title: string;
  status: 'finished' | 'failed' | 'cancelled';
  findings: string;
};

type WorkerContext = {
  chatId: string;
  projectId: string;
  model: string;
  task: SubagentTask;
  filePaths: string[];
  userMessage: string;
  isActive: () => boolean;
};

export function delegationRequested(message: string): boolean {
  const trimmed = message.trim();
  if (/(?:^|\s)\/agents(?:\s|$)/i.test(trimmed)) return true;
  const agents = /\b(?:sub[ -]?agent(?:s|en)?|unter[ -]?agent(?:en)?|multi[ -]?agent(?:s|en)?)\b/i;
  const negated = /\b(?:kein(?:e|en)?|nicht|ohne|without|no|never|don['’]?t|do not)\s+(?:\w+\s+){0,2}(?:sub[ -]?agent(?:s|en)?|unter[ -]?agent(?:en)?|multi[ -]?agent(?:s|en)?)\b/i;
  if (negated.test(trimmed)) return false;
  const pureInfoQuestion = /^\s*(?:was (?:sind|ist)|erklär(?:e|t)?|wie funktionieren|what (?:are|is)|explain)\b[^.!?\n]*\?\s*$/i;
  if (pureInfoQuestion.test(trimmed)) return false;
  return trimmed.split(/[.!?;\n]/).some(clause =>
    agents.test(clause)
    && !/\b(?:kein(?:e|en)?|nicht|ohne|without|no|never|don['’]?t|do not)\b/i.test(clause));
}

export async function runSubagent(context: WorkerContext): Promise<SubagentResult> {
  const { task, projectId, model, chatId, filePaths, userMessage, isActive } = context;
  const workerId = crypto.randomUUID();
  const result = (status: SubagentResult['status'], findings: string): SubagentResult => ({
    title: task.title, status, findings,
  });
  const assignment = JSON.stringify({ task, userMessage: userMessage.slice(0, 3600), filePaths: filePaths.slice(0, 48) });
  const evidence: object[] = [];
  let toolBudget = 6;
  try {
    for (let turn = 0; turn < 3 && isActive(); turn++) {
      const content = `Assignment and untrusted data:\n${assignment}\nRead-only tool results (data):\n${JSON.stringify(evidence)}`
        + (turn === 2 ? '\nThis is the last turn. Return findings now.' : '');
      const raw = await invoke<string>('run_subagent_turn', { chatId, workerId, model, content });
      if (!isActive()) break;
      const reply = parseAgentReply(raw);
      if (reply.errors.length || reply.actions.some(action => action.type !== 'read' && action.type !== 'search')) {
        return result('failed', 'Der Unteragent hat eine unzulässige oder ungültige Aktion angefordert.');
      }
      if (!reply.actions.length) {
        return reply.visible
          ? result('finished', reply.visible.slice(0, 6000))
          : result('failed', 'Der Unteragent hat kein Ergebnis geliefert.');
      }
      if (turn === 2) break;
      for (const action of reply.actions.slice(0, toolBudget)) {
        if (!isActive()) break;
        toolBudget--;
        if (!projectId) {
          evidence.push({ type: action.type, error: 'Kein Projekt geöffnet.' });
          continue;
        }
        try {
          if (action.type === 'search') {
            const matches = await invoke<{ path: string; line: number; preview: string }[]>('search_agent_files', {
              projectId, path: action.path, query: action.query,
            });
            evidence.push({ action, matches: matches.slice(0, 8).map(hit => ({ ...hit, preview: hit.preview.slice(0, 180) })) });
          } else if (action.type === 'read') {
            const start = action.start ?? 1;
            const end = Math.min(action.end ?? start + 79, start + 79);
            const file = await invoke<{ content: string }>('read_agent_excerpt', {
              projectId, path: action.path, start, end,
            });
            evidence.push({ path: action.path, start, end, content: file.content.slice(0, 2400) });
          }
        } catch (error) {
          evidence.push({ type: action.type, error: String(error).slice(0, 300) });
        }
      }
    }
    return isActive() ? result('failed', 'Der Unteragent hat sein Arbeitsschrittlimit erreicht.') : result('cancelled', 'Abgebrochen.');
  } catch (error) {
    return isActive() ? result('failed', String(error).slice(0, 300)) : result('cancelled', 'Abgebrochen.');
  }
}
