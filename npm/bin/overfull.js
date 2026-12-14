#!/usr/bin/env node
// Runs the overfull binary with the arguments, standard streams and exit code of this
// process. All behaviour lives in the binary; see ../lib/resolve.js for how it is found.
import { spawn } from 'node:child_process';
import { plan } from '../lib/resolve.js';

const run = plan();
if (run.error) {
  process.stderr.write(`overfull: ${run.error}\n`);
  process.exit(127);
}
const child = spawn(run.command, [...run.args, ...process.argv.slice(2)], { stdio: 'inherit' });
// A signal sent to the launcher (Ctrl-C reaches both already) goes on to the child.
for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
  process.on(sig, () => child.kill(sig));
}
child.on('error', (e) => {
  process.stderr.write(`overfull: cannot run ${run.command}: ${e.message}\n`);
  process.exit(127);
});
child.on('exit', (code, signal) => {
  if (signal) {
    process.removeAllListeners(signal);
    process.kill(process.pid, signal);
  } else {
    process.exit(code ?? 1);
  }
});
