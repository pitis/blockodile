import { isMainThread } from 'node:worker_threads';
import { decisionWorker } from './commands/hook.js';
import { main } from './main.js';

// The hook runs its decision in a worker started from this same bundle.
if (isMainThread) process.exitCode = await main(process.argv.slice(2));
else decisionWorker();
