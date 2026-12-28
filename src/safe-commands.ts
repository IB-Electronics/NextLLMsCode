// Low-risk local developer commands auto-approved in "Code" permission mode.
// Destructive, privilege-escalation, or shell-host commands are strictly denied first.

const DENY_PROGRAMS = new Set([
  'rm', 'del', 'erase', 'rmdir', 'rd', 'format', 'diskpart', 'shutdown', 'reboot',
  'reg', 'regedit', 'netsh', 'sc', 'schtasks', 'icacls', 'takeown', 'chmod', 'chown',
  'kill', 'taskkill', 'pkill', 'killall', 'sudo', 'su', 'runas', 'doas',
  'cmd', 'powershell', 'pwsh', 'wscript', 'cscript', 'mshta', 'rundll32', 'regsvr32',
  'bash', 'sh', 'zsh', 'fish', 'curl', 'wget', 'nc', 'ncat', 'ssh', 'scp', 'sftp',
]);

const DENY_ARG_PATTERNS = [
  /[|;&`$]/,
  /\$\(/,
  /^--?force$/i,
  /^--hard$/i,
  /^-(?:rf|fr|fd|fdx)$/i,
  /^(?:publish|unpublish|deploy|destroy|push|reset|rebase|force-push)$/i,
];

const UNIVERSAL_READONLY_FLAGS = new Set([
  '--version', '-v', '-V', '--help', '-h', 'help', 'version', '--list', '--info',
]);

const KNOWN_DEV_TOOLS = new Set([
  'node', 'npm', 'npx', 'pnpm', 'pnpx', 'yarn', 'bun', 'bunx', 'deno',
  'python', 'python3', 'py', 'pip', 'pip3', 'uv', 'poetry', 'pytest', 'ruff', 'mypy', 'flake8', 'pylint', 'black', 'isort', 'bandit', 'pyright',
  'cargo', 'rustc', 'rustup', 'rustfmt', 'clippy-driver',
  'git', 'gh', 'go', 'gofmt', 'golangci-lint',
  'dotnet', 'java', 'javac', 'mvn', 'gradle', 'gradlew',
  'php', 'composer', 'ruby', 'bundle', 'gem', 'swift', 'zig',
  'flutter', 'dart', 'cmake', 'ctest', 'make', 'ninja',
  'gcc', 'g++', 'clang', 'clang++', 'docker', 'kubectl', 'terraform',
  'tsc', 'vite', 'vitest', 'jest', 'eslint', 'prettier', 'biome', 'oxlint',
  'rg', 'fd', 'tree', 'jq', 'wc', 'diff', 'which', 'where', 'whoami', 'pwd', 'uname', 'ver',
]);

const ALLOW_COMBOS = new Set<string>();

function addCombos(program: string, subcommands: readonly string[]) {
  for (const sub of subcommands) {
    ALLOW_COMBOS.add(`${program} ${sub}`.toLowerCase());
  }
}

// 1. JS / TS Package Managers & Scripts (4 * ~120 = ~480+ explicit entries)
const JS_COMMON_SCRIPTS = [
  'dev', 'start', 'build', 'test', 'lint', 'format', 'fmt', 'check', 'typecheck', 'type-check',
  'preview', 'serve', 'watch', 'compile', 'clean', 'generate', 'codegen', 'docs', 'storybook',
  'e2e', 'unit', 'integration', 'coverage', 'verify', 'prepare', 'validate', 'analyze',
  'check:types', 'check:lint', 'check:format', 'check:all', 'lint:fix', 'lint:check',
  'format:check', 'format:write', 'test:unit', 'test:e2e', 'test:watch', 'test:ci',
  'test:coverage', 'build:prod', 'build:dev', 'build:client', 'build:server', 'build:app',
  'build:types', 'build:css', 'build:js', 'build:assets', 'dev:client', 'dev:server',
  'start:dev', 'start:prod', 'db:generate', 'db:push', 'prisma:generate', 'tauri:build',
  'tauri:dev', 'tsc', 'vite', 'vitest', 'jest', 'eslint', 'prettier', 'biome',
];

const JS_PM_SUBCOMMANDS = [
  'install', 'i', 'ci', 'test', 't', 'start', 'build', 'ls', 'list', 'outdated', 'audit',
  'view', 'info', 'why', 'explain', 'doctor', 'version', 'help', 'fund', 'prefix', 'root',
  'bin', 'pack --dry-run', 'pkg get', 'config list', 'cache verify', 'store status', 'env list',
  'workspaces info', 'check', 'pm ls', 'pm cache',
];

for (const pm of ['npm', 'pnpm', 'yarn', 'bun']) {
  addCombos(pm, JS_PM_SUBCOMMANDS);
  addCombos(pm, JS_COMMON_SCRIPTS);
  addCombos(pm, JS_COMMON_SCRIPTS.map(s => `run ${s}`));
  addCombos(pm, JS_COMMON_SCRIPTS.map(s => `exec ${s}`));
}

// 2. npx / pnpx / bunx / node / deno (~180+ entries)
const NPX_SAFE_TOOLS = [
  'tsc', 'tsc --noemit', 'vite', 'vite build', 'vite preview', 'vitest', 'vitest run',
  'jest', 'eslint', 'prettier', 'prettier --check', 'prettier --write', 'biome', 'biome check',
  'oxlint', 'tailwindcss', 'postcss', 'esbuild', 'rollup', 'webpack', 'tsx', 'ts-node',
  'prisma generate', 'prisma validate', 'prisma format', 'drizzle-kit check', 'drizzle-kit generate',
  'svelte-check', 'astro check', 'next lint', 'next build', 'next typegen', 'nuxt typecheck',
  'vue-tsc', 'vue-tsc --noemit', 'stylelint', 'markdownlint', 'knip', 'depcheck', 'madge',
  'size-limit', 'playwright --version', 'cypress --version', 'tauri --version', 'tauri info',
  'changeset status', 'turbo build', 'turbo lint', 'turbo test', 'turbo typecheck',
];
addCombos('npx', NPX_SAFE_TOOLS);
addCombos('pnpx', NPX_SAFE_TOOLS);
addCombos('bunx', NPX_SAFE_TOOLS);

addCombos('node', [
  '--check', '-c', '--test', '--version', '-v', '--help', '-h', '--v8-options',
  '--experimental-strip-types --check',
]);

addCombos('deno', [
  'check', 'test', 'lint', 'fmt', 'fmt --check', 'info', 'doc', 'types', 'task',
  'task dev', 'task build', 'task test', 'task lint', 'task check', 'vendor',
]);

// 3. Python ecosystem (~140+ entries)
addCombos('python', [
  '--version', '-v', '-m py_compile', '-m compileall', '-m pytest', '-m unittest',
  '-m pip list', '-m pip show', '-m pip check', '-m pip freeze', '-m pip install',
  '-m venv', '-m mypy', '-m ruff', '-m flake8', '-m pylint', '-m black', '-m black --check',
  '-m isort', '-m isort --check', '-m bandit', '-m json.tool', '-m sysconfig', '-m site',
  '-m build', '-m doctest',
]);
addCombos('python3', [
  '--version', '-v', '-m py_compile', '-m compileall', '-m pytest', '-m unittest',
  '-m pip list', '-m pip show', '-m pip check', '-m pip freeze', '-m pip install',
  '-m venv', '-m mypy', '-m ruff', '-m flake8', '-m pylint', '-m black --check', '-m json.tool',
]);
addCombos('py', [
  '--version', '-v', '-m py_compile', '-m compileall', '-m pytest', '-m unittest',
  '-m pip list', '-m pip show', '-m pip check', '-m pip install', '-m venv', '-m mypy', '-m ruff',
]);
for (const pip of ['pip', 'pip3']) {
  addCombos(pip, ['install', 'list', 'show', 'check', 'freeze', 'config list', 'cache info', 'debug']);
}
addCombos('uv', [
  'sync', 'lock', 'venv', 'tree', 'pip install', 'pip list', 'pip show', 'pip check', 'pip freeze',
  'run pytest', 'run ruff', 'run mypy', 'run pyright', 'run black', 'run isort',
]);
addCombos('poetry', [
  'install', 'check', 'show', 'lock', 'env info', 'run pytest', 'run ruff', 'run mypy',
]);
for (const pyTool of ['pytest', 'ruff', 'mypy', 'flake8', 'pylint', 'black', 'isort', 'bandit', 'pyright']) {
  addCombos(pyTool, ['.', '--check', '--version', '--help', 'check', 'src', 'tests', 'app']);
}

// 4. Rust / Cargo (~80+ entries)
addCombos('cargo', [
  'build', 'build --release', 'check', 'check --all-targets', 'test', 'test --lib',
  'clippy', 'clippy --all-targets', 'fmt', 'fmt --check', 'doc', 'doc --no-deps',
  'tree', 'metadata', 'verify-project', 'pkgid', 'locate-project', 'bench', 'fetch',
  'update', 'audit', 'outdated', 'run', 'nextest', 'nextest run', 'clean', 'version',
]);
addCombos('rustc', ['--version', '--print target-list', '--print cfg', '--explain']);
addCombos('rustup', ['show', 'target list', 'component list', 'toolchain list', 'which', 'check']);
addCombos('rustfmt', ['--check', '--version']);

// 5. Git read-only & safe inspection (~80+ entries)
addCombos('git', [
  'status', 'status -s', 'status --short', 'diff', 'diff --stat', 'diff --cached', 'diff --staged',
  'log', 'log --oneline', 'log -n', 'show', 'branch', 'branch -a', 'branch -r', 'branch --list',
  'tag', 'tag -l', 'tag --list', 'rev-parse', 'rev-list', 'ls-files', 'ls-tree', 'describe',
  'shortlog', 'blame', 'grep', 'remote -v', 'remote show', 'config --list', 'config --get',
  'stash list', 'reflog', 'whatchanged', 'name-rev', 'merge-base', 'check-ignore', 'check-attr',
  'count-objects', 'var', 'version', '--version', 'worktree list',
]);

// 6. Go, .NET, Java, C/C++, PHP, Ruby, Swift, Zig, Flutter/Dart, Docker/K8s, CLI (~160+ entries)
addCombos('go', ['build', 'test', 'vet', 'fmt', 'mod tidy', 'mod download', 'mod verify', 'mod graph', 'list', 'env', 'doc', 'version']);
addCombos('gofmt', ['-l', '-d', '-w', '--help']);
addCombos('golangci-lint', ['run', 'version', 'linters']);
addCombos('dotnet', ['build', 'test', 'restore', 'format', 'list', 'info', '--info', '--list-sdks', '--list-runtimes', '--version']);
addCombos('java', ['-version', '--version']);
addCombos('javac', ['-version', '--version']);
addCombos('mvn', ['compile', 'test', 'package', 'verify', 'validate', 'dependency:tree', '-version']);
for (const gr of ['gradle', 'gradlew']) {
  addCombos(gr, ['build', 'test', 'check', 'assemble', 'dependencies', 'tasks', '--version']);
}
addCombos('php', ['-l', '-v', '-m', '-i', '--version']);
addCombos('composer', ['install', 'validate', 'show', 'outdated', 'audit', 'dump-autoload', 'test', 'check-platform-reqs']);
addCombos('ruby', ['-c', '-v', '--version']);
addCombos('bundle', ['install', 'check', 'list', 'info', 'exec rspec', 'exec rubocop']);
addCombos('swift', ['build', 'test', 'package describe', 'package show-dependencies', '--version']);
addCombos('zig', ['build', 'test', 'fmt --check', 'version']);
addCombos('flutter', ['doctor', 'analyze', 'test', 'pub get', 'pub deps', 'build', '--version']);
addCombos('dart', ['analyze', 'test', 'format', 'pub get', 'compile', '--version']);
addCombos('cmake', ['--version', '--build', '-S', '.']);
addCombos('ctest', ['--test-dir', '--output-on-failure', '--version']);
addCombos('make', ['build', 'test', 'check', 'lint', 'clean', 'all', '--version']);
addCombos('ninja', ['--version', '-t targets']);
for (const cc of ['gcc', 'g++', 'clang', 'clang++']) {
  addCombos(cc, ['-fsyntax-only', '--version', '-v']);
}
addCombos('docker', ['ps', 'images', 'version', 'info', 'logs', 'inspect', 'compose ps', 'compose config', 'network ls', 'volume ls']);
addCombos('kubectl', ['version', 'get', 'describe', 'logs', 'config current-context', 'config get-contexts']);
addCombos('gh', ['status', 'pr list', 'pr view', 'pr status', 'pr checks', 'issue list', 'issue view', 'repo view', 'run list', 'run view', '--version']);
for (const cli of ['rg', 'fd', 'tree', 'jq', 'wc', 'diff', 'which', 'where', 'whoami', 'pwd', 'uname', 'ver']) {
  addCombos(cli, ['', '.', '--version', '--help']);
}

export const LOW_RISK_COMMAND_COUNT = ALLOW_COMBOS.size;

export function isLowRiskCodeCommand(program: string, args: string[]): boolean {
  const prog = program.trim().toLowerCase().replace(/\.exe$/, '');
  if (!prog || DENY_PROGRAMS.has(prog)) return false;

  for (const arg of args) {
    const trimmed = arg.trim();
    if (DENY_ARG_PATTERNS.some(pattern => pattern.test(trimmed))) return false;
    // Block inline code execution flags in dynamic runtimes
    if ((prog === 'node' || prog === 'python' || prog === 'python3' || prog === 'py' || prog === 'ruby' || prog === 'php')
      && (trimmed === '-e' || trimmed === '--eval' || (prog !== 'node' && trimmed === '-c') || trimmed === '-r')) {
      return false;
    }
    if (prog === 'git' && (trimmed === '-D' || trimmed === '-d' || trimmed === '--delete')) {
      return false;
    }
  }

  if (args.length === 1 && UNIVERSAL_READONLY_FLAGS.has(args[0].trim()) && KNOWN_DEV_TOOLS.has(prog)) {
    return true;
  }

  const normalizedArgs = args.map(a => a.trim().toLowerCase()).filter(Boolean);
  if (!normalizedArgs.length) {
    return ALLOW_COMBOS.has(`${prog} `);
  }

  const first = normalizedArgs[0];
  const firstTwo = normalizedArgs.length >= 2 ? `${first} ${normalizedArgs[1]}` : first;
  const firstThree = normalizedArgs.length >= 3 ? `${firstTwo} ${normalizedArgs[2]}` : firstTwo;

  return ALLOW_COMBOS.has(`${prog} ${firstThree}`)
    || ALLOW_COMBOS.has(`${prog} ${firstTwo}`)
    || ALLOW_COMBOS.has(`${prog} ${first}`);
}
