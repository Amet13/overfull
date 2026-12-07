export {
  type AnnotationOptions,
  escapeData,
  escapeProperty,
  githubAnnotations,
} from './annotations.js';
export { mergeDuplicateFindings, mergeOutput } from './dedupe.js';
export { formatHtml, type HtmlOptions, type ProposedFix } from './html.js';
export { formatHuman, type HumanOptions } from './human.js';
export { formatJson } from './json.js';
export { limitProblems, onlyRules } from './limit.js';
export {
  escapeMarkdown,
  formatMarkdown,
  MARKDOWN_MAX_BYTES,
  MARKDOWN_PER_RULE,
  type MarkdownOptions,
} from './markdown.js';
export { formatSarif, type SarifOptions } from './sarif.js';
export {
  formatLocation,
  neutralizeWorkflowCommands,
  oneLine,
  RUNNER_WHITESPACE,
  safeLines,
  sortedProblems,
  sortProblems,
} from './shared.js';
