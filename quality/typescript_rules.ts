// SPDX-License-Identifier: AGPL-3.0-only
// Refuses what tsc allows and Kashkol's TypeScript does not: any, casts, the
// non-null !, and comments that silence tsc. Run by check.sh, beside a
// node_modules with the tsc in use:
//   node typescript_rules.ts TSCONFIG...
import ts from 'typescript'

function readConfig(file: string): ts.ParsedCommandLine {
  const config = ts.getParsedCommandLineOfConfigFile(file, {}, {
    ...ts.sys,
    onUnRecoverableConfigFileDiagnostic: diagnostic => {
      throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n'))
    },
  })
  if (!config) throw new Error(`cannot read ${file}`)
  return config
}

function report(source: ts.SourceFile, position: number, what: string): void {
  const { line } = source.getLineAndCharacterOfPosition(position)
  ts.sys.write(`${source.fileName}:${line + 1}: ${what}\n`)
}

// A call such as JSON.parse gives `any` without saying so. It is allowed only
// where it becomes `unknown` at once.
function isLooseValue(node: ts.Node, checker: ts.TypeChecker): boolean {
  const gives = ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isAwaitExpression(node) ||
    ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node) ||
    ts.isTaggedTemplateExpression(node)
  if (!gives || !(checker.getTypeAtLocation(node).flags & ts.TypeFlags.Any)) return false
  const wanted = checker.getContextualType(node)
  return !wanted || !(wanted.flags & ts.TypeFlags.Unknown)
}

function refused(node: ts.Node, checker: ts.TypeChecker): string | null {
  if (node.kind === ts.SyntaxKind.AnyKeyword) return 'any'
  if (ts.isAsExpression(node) || ts.isTypeAssertionExpression(node)) return 'a cast'
  const isSure = (ts.isVariableDeclaration(node) || ts.isPropertyDeclaration(node)) &&
    node.exclamationToken !== undefined
  if (ts.isNonNullExpression(node) || isSure) return 'a non-null !'
  if (isLooseValue(node, checker)) return 'a value of type any: take it as unknown and check it'
  return null
}

/** How many places in the files of one tsconfig are refused. */
function check(file: string): number {
  const config = readConfig(file)
  const program = ts.createProgram(config.fileNames, config.options)
  const checker = program.getTypeChecker()
  let found = 0
  for (const name of config.fileNames) {
    const source = program.getSourceFile(name)
    if (!source) throw new Error(`cannot read ${name}`)
    for (const comment of source.text.matchAll(/@ts-(?:ignore|expect-error|nocheck)/g)) {
      report(source, comment.index, comment[0])
      found += 1
    }
    const visit = (node: ts.Node): void => {
      const what = refused(node, checker)
      if (what !== null) {
        report(source, node.getStart(source), what)
        found += 1
      }
      ts.forEachChild(node, visit)
    }
    visit(source)
  }
  return found
}

const files = ts.sys.args
if (files.length === 0) throw new Error('usage: typescript_rules.ts TSCONFIG...')
const found = files.map(check).reduce((sum, count) => sum + count, 0)
ts.sys.exit(found === 0 ? 0 : 1)
