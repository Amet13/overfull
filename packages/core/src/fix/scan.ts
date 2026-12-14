/**
 * A small LaTeX scanner for the fixers: which characters of a source file are running
 * text. It is not a parser. Where it is unsure it marks a character as not text, so a
 * fixer leaves it alone.
 */

/** A character of a verbatim block, a comment, a file name, a key or a definition. */
export const RAW = 1;
/** A character in math mode. */
export const MATH = 2;
/** A character in a table or another alignment environment (where `&` is meant). */
export const ALIGN = 4;

const VERBATIM_ENVS = new Set([
  'verbatim',
  'Verbatim',
  'lstlisting',
  'minted',
  'comment',
  'filecontents',
  'tikzpicture',
  'pgfpicture',
]);
const MATH_ENVS = new Set([
  'math',
  'displaymath',
  'equation',
  'align',
  'alignat',
  'flalign',
  'gather',
  'multline',
  'eqnarray',
  'split',
  'subequations',
]);
const ALIGN_ENVS = new Set([
  'tabular',
  'tabularx',
  'tabulary',
  'tabu',
  'longtable',
  'supertabular',
  'array',
  'matrix',
  'pmatrix',
  'bmatrix',
  'Bmatrix',
  'vmatrix',
  'Vmatrix',
  'smallmatrix',
  'cases',
  'align',
  'alignat',
  'flalign',
  'eqnarray',
  'split',
  'aligned',
  'alignedat',
  'IEEEeqnarray',
]);

/** Commands whose arguments are file names, keys or settings, never running text. */
const RAW_COMMAND =
  /^(?:(?:no)?[a-z]*cite[a-z]*|[a-z]*ref|label|input|include|subfile|includegraphics|includepdf|url|href|nolinkurl|path|bibliography|bibliographystyle|addbibresource|usepackage|RequirePackage|documentclass|LoadClass|usetikzlibrary|graphicspath|hypersetup|lstinputlisting|verbatiminput|lstset|setmainfont|setsansfont|setmonofont|newcommand|renewcommand|providecommand|DeclareRobustCommand|newenvironment|renewenvironment|def|edef|gdef|xdef|let|newif|setlength|addtolength|counterwithin|newcounter|setcounter|addtocounter|DeclareMathOperator|DeclareMathAlphabet|hyperlink|hypertarget|pdfbookmark|index|glossary|newglossaryentry|newacronym|bibitem|begin|end|pagestyle|thispagestyle|geometry|color|textcolor|definecolor|colorlet)\*?$/;

const isLetter = (c: string | undefined) => c !== undefined && /[A-Za-z]/.test(c);

/** Index just after the balanced `{…}` group that starts at `i`, or the end of `src`. */
function endOfGroup(src: string, i: number): number {
  let depth = 0;
  for (let j = i; j < src.length; j++) {
    const c = src[j];
    if (c === '\\') j++;
    else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return j + 1;
  }
  return src.length;
}

/** Index just after the `[…]` group that starts at `i` (no nesting inside), or `i`. */
function endOfOptional(src: string, i: number): number {
  const close = src.indexOf(']', i);
  const nl = src.indexOf('\n\n', i);
  return close < 0 || (nl >= 0 && nl < close) ? i : close + 1;
}

/** The environment name in `{name}` at `i`, and the index after it. */
function envName(src: string, i: number): { name: string; end: number } | undefined {
  const m = /^\{([A-Za-z]+\*?)\}/.exec(src.slice(i, i + 40));
  return m ? { name: (m[1] as string).replace(/\*$/, ''), end: i + m[0].length } : undefined;
}

/** The scanner's state while it walks one file. */
class Scanner {
  readonly flags: Uint8Array;
  private readonly stack: string[] = [];
  private mathUntil: '$' | '$$' | ')' | ']' | undefined;
  private mathFrom = 0;
  private alignFrom = -1;

  private readonly src: string;

  constructor(src: string) {
    this.src = src;
    this.flags = new Uint8Array(src.length);
  }

  private mark(from: number, to: number, f: number): void {
    for (let k = from; k < to && k < this.flags.length; k++)
      this.flags[k] = (this.flags[k] as number) | f;
  }

  private count(set: Set<string>): number {
    return this.stack.filter((n) => set.has(n)).length;
  }

  run(): Uint8Array {
    const { src } = this;
    const doc = src.indexOf('\\begin{document}');
    if (doc >= 0) this.mark(0, doc, RAW);
    let i = 0;
    while (i < src.length) i = this.step(i);
    this.finish();
    return this.flags;
  }

  /** Handles what starts at `i`; returns where to go on. */
  private step(i: number): number {
    const c = this.src[i];
    if (c === '%') return this.comment(i);
    if (c === '$') return this.dollar(i);
    if (c !== '\\') return i + 1;
    const next = this.src[i + 1];
    if (next === '(' || next === '[' || next === ')' || next === ']')
      return this.mathDelim(i, next);
    if (!isLetter(next)) {
      // `\&`, `\_`, `\\`, `\$`: an escape, never text to fix.
      this.mark(i, i + 2, RAW);
      return i + 2;
    }
    return this.command(i);
  }

  private comment(i: number): number {
    const nl = this.src.indexOf('\n', i);
    const end = nl < 0 ? this.src.length : nl;
    this.mark(i, end, RAW);
    return end;
  }

  private dollar(i: number): number {
    const token = this.src[i + 1] === '$' ? '$$' : '$';
    if (this.mathUntil === token) {
      this.mark(this.mathFrom, i + token.length, MATH);
      this.mathUntil = undefined;
    } else if (this.mathUntil === undefined) {
      this.mathUntil = token;
      this.mathFrom = i;
    }
    return i + token.length;
  }

  private mathDelim(i: number, next: string): number {
    if (next === '(' || next === '[') {
      if (this.mathUntil === undefined) {
        this.mathUntil = next === '(' ? ')' : ']';
        this.mathFrom = i;
      }
    } else if (this.mathUntil === next) {
      this.mark(this.mathFrom, i + 2, MATH);
      this.mathUntil = undefined;
    }
    return i + 2;
  }

  private command(i: number): number {
    const { src } = this;
    let j = i + 1;
    while (isLetter(src[j])) j++;
    const name = src.slice(i + 1, j);
    if (name === 'verb') return this.verb(i, j);
    if (name === 'begin' || name === 'end') {
      const env = envName(src, j);
      if (env) return name === 'begin' ? this.begin(i, env) : this.end(i, env);
    }
    if (RAW_COMMAND.test(name)) return this.rawCommand(i, j, name);
    if (name === 'makeatletter') {
      const close = src.indexOf('\\makeatother', j);
      const end = close < 0 ? src.length : close;
      this.mark(i, end, RAW);
      return end;
    }
    return j;
  }

  private verb(i: number, j: number): number {
    const { src } = this;
    const delim = src[j] === '*' ? src[j + 1] : src[j];
    const from = src[j] === '*' ? j + 2 : j + 1;
    const close = delim ? src.indexOf(delim, from) : -1;
    const end = close < 0 ? src.length : close + 1;
    this.mark(i, end, RAW);
    return end;
  }

  private begin(i: number, env: { name: string; end: number }): number {
    const { src } = this;
    if (VERBATIM_ENVS.has(env.name)) {
      const close = src.indexOf(`\\end{${env.name}`, env.end);
      const end = close < 0 ? src.length : close;
      this.mark(i, end, RAW);
      return end;
    }
    if (ALIGN_ENVS.has(env.name) && this.count(ALIGN_ENVS) === 0) this.alignFrom = env.end;
    this.stack.push(env.name);
    if (MATH_ENVS.has(env.name) && this.count(MATH_ENVS) === 1) this.mathFrom = env.end;
    return env.end;
  }

  private end(i: number, env: { name: string; end: number }): number {
    const at = this.stack.lastIndexOf(env.name);
    if (at < 0) return env.end;
    this.stack.length = at;
    if (ALIGN_ENVS.has(env.name) && this.count(ALIGN_ENVS) === 0 && this.alignFrom >= 0)
      this.mark(this.alignFrom, i, ALIGN);
    if (MATH_ENVS.has(env.name) && this.count(MATH_ENVS) === 0) this.mark(this.mathFrom, i, MATH);
    return env.end;
  }

  /** A command whose arguments are not running text: the command and its arguments. */
  private rawCommand(i: number, j: number, name: string): number {
    const { src } = this;
    let end = j;
    if (src[end] === '*') end++;
    for (;;) {
      const before = end;
      if (src[end] === '[') end = endOfOptional(src, end);
      else if (src[end] === '{') end = endOfGroup(src, end);
      else if (src[end] === '=' || (src[end] === '\\' && name === 'let')) end++;
      else if (/[ \t]/.test(src[end] ?? '') && /^\s*[[{]/.test(src.slice(end, end + 8))) end++;
      if (end === before) break;
    }
    this.mark(i, end, RAW);
    return Math.max(end, j);
  }

  /** Math or an environment left open: what follows is not trusted. */
  private finish(): void {
    const { src } = this;
    if (this.mathUntil !== undefined) this.mark(this.mathFrom, src.length, MATH);
    if (this.count(ALIGN_ENVS) > 0 && this.alignFrom >= 0)
      this.mark(this.alignFrom, src.length, ALIGN);
    if (this.count(MATH_ENVS) > 0) this.mark(this.mathFrom, src.length, MATH);
  }
}

/**
 * One flag set per UTF-16 unit of `src` (`RAW`, `MATH`, `ALIGN`); 0 is running text.
 * Everything before `\begin{document}` is raw, when the file has one.
 */
export const classify = (src: string): Uint8Array => new Scanner(src).run();
