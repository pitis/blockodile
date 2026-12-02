import { existsSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import { userHome } from '../home.js';

/** Is `exe` on PATH, or does the agent's own folder exist in the home? */
export const detectAgent = (exe: string, homeDir: string) =>
  process.env.PATH?.split(delimiter).some((d) => d && existsSync(join(d, exe))) === true ||
  existsSync(join(userHome(), homeDir));
