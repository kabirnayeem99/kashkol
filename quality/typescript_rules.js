// SPDX-License-Identifier: AGPL-3.0-only
// Refuses what tsc allows and Kashkol's TypeScript does not: any, casts, the
// non-null !, and comments that silence tsc. Run by check.sh:
//   node typescript_rules.js PATH_OF_TSC FOLDER_WITH_TSCONFIG
'use strict'
const fs = require('node:fs')
const path = require('node:path')

const [tsc, folder] = process.argv.slice(2)
// The compiler API that comes with this tsc
const ts = require(path.join(path.dirname(fs.realpathSync(tsc)), '..', 'lib', 'typescript.js'))

const config = ts.getParsedCommandLineOfConfigFile(path.join(folder, 'tsconfig.json'), {}, {
  ...ts.sys,
  onUnRecoverableConfigFileDiagnostic: diagnostic => {
    throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n'))
  },
})
const program = ts.createProgram(config.fileNames, config.options)
const checker = program.getTypeChecker()

function report(source, position, what) {
  const { line } = source.getLineAndCharacterOfPosition(position)
  console.log(`${path.relative(process.cwd(), source.fileName)}:${line + 1}: ${what}`)
  process.exitCode = 1
}

// A call such as JSON.parse gives `any` without saying so. It is allowed only
// where it becomes `unknown` at once.
function isLooseValue(node) {
  const gives = ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isAwaitExpression(node) ||
    ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node) ||
    ts.isTaggedTemplateExpression(node)
  if (!gives || !(checker.getTypeAtLocation(node).flags & ts.TypeFlags.Any)) return false
  const wanted = checker.getContextualType(node)
  return !wanted || !(wanted.flags & ts.TypeFlags.Unknown)
}

function refused(node) {
  if (node.kind === ts.SyntaxKind.AnyKeyword) return 'any'
  if (ts.isAsExpression(node) || ts.isTypeAssertionExpression(node)) return 'a cast'
  if (ts.isNonNullExpression(node) || node.exclamationToken) return 'a non-null !'
  if (isLooseValue(node)) return 'a value of type any: take it as unknown and check it'
  return null
}

for (const name of config.fileNames) {
  const source = program.getSourceFile(name)
  for (const comment of source.text.matchAll(/@ts-(ignore|expect-error|nocheck)/g)) {
    report(source, comment.index, comment[0])
  }
  const visit = node => {
    const what = refused(node)
    if (what) report(source, node.getStart(source), what)
    ts.forEachChild(node, visit)
  }
  visit(source)
}
