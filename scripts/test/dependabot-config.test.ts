/** .github/dependabot.yml: one weekly pull request for every ecosystem (a multi-ecosystem group). */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';

const config = parse(
  readFileSync(new URL('../../.github/dependabot.yml', import.meta.url), 'utf8'),
);
const workflow = readFileSync(
  new URL('../../.github/workflows/dependabot-automerge.yml', import.meta.url),
  'utf8',
);

describe('dependabot.yml', () => {
  it('puts every ecosystem in the one weekly group, with patterns and the cooldown', () => {
    expect(Object.keys(config['multi-ecosystem-groups'])).toEqual(['weekly']);
    expect(config['multi-ecosystem-groups'].weekly.schedule).toEqual({
      interval: 'weekly',
      day: 'monday',
    });
    const ecosystems = config.updates.map(
      (u: { 'package-ecosystem': string }) => u['package-ecosystem'],
    );
    expect(ecosystems.sort()).toEqual(['docker', 'github-actions', 'npm']);
    for (const u of config.updates) {
      expect(u['multi-ecosystem-group'], u['package-ecosystem']).toBe('weekly');
      expect(u.patterns).toEqual(['*']);
      expect(u.schedule).toBeUndefined();
      expect(u.cooldown['default-days']).toBe(7);
    }
  });

  it('keeps the npm ignores and the template workflows', () => {
    const npm = config.updates.find(
      (u: { 'package-ecosystem': string }) => u['package-ecosystem'] === 'npm',
    );
    expect(npm.ignore.map((i: { 'dependency-name': string }) => i['dependency-name'])).toEqual([
      'typescript',
      'pnpm',
    ]);
    const actions = config.updates.find(
      (u: { 'package-ecosystem': string }) => u['package-ecosystem'] === 'github-actions',
    );
    expect(actions.directories).toEqual(['/', '/templates/thesis', '/templates/paper']);
  });

  it('the labeller holds back a pull request with any major update', () => {
    expect(workflow).toContain('updated-dependencies-json');
    expect(workflow).toContain('select(.updateType == "version-update:semver-major")');
    expect(workflow).toContain('prerelease-guard.sh');
  });
});
