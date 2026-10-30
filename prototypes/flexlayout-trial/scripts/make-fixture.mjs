// Generates a synthetic multi-repository tree for the tree and layout trials.
// Usage: node scripts/make-fixture.mjs [targetDir] [repoCount] [bigDirFiles]
// The fixture is plain directories; no Git repositories are created or modified.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const target = path.resolve(process.argv[2] || path.join(here, "..", ".fixture"));
const repoCount = Number(process.argv[3] || 200);
const bigDirFiles = Number(process.argv[4] || 5000);

fs.rmSync(target, { recursive: true, force: true });
fs.mkdirSync(target, { recursive: true });

const write = (p, text) => {
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, text);
};

let files = 0;
for (let i = 0; i < repoCount; i++) {
  const repo = path.join(target, `repo-${String(i).padStart(3, "0")}`);
  // Every repo gets a README.md so basename collisions are realistic.
  write(path.join(repo, "README.md"), `# repo-${i}\n\nFixture repository.\n`);
  write(path.join(repo, "pom.xml"), `<project><artifactId>repo-${i}</artifactId></project>\n`);
  write(path.join(repo, "src/main/java/App.java"), `class App { /* repo-${i} */ }\n`);
  write(path.join(repo, "src/test/java/AppTest.java"), `class AppTest {}\n`);
  write(path.join(repo, "docs/spec.md"), `# Spec ${i}\n\n> Decision: fixture.\n`);
  files += 5;
}

// One very large directory for virtualization and lazy-load measurements.
const big = path.join(target, "repo-007", "generated");
fs.mkdirSync(big, { recursive: true });
for (let i = 0; i < bigDirFiles; i++) {
  fs.writeFileSync(path.join(big, `Generated${String(i).padStart(5, "0")}.java`), "");
}
files += bigDirFiles;

// A Markdown sample used by the editor panel.
write(
  path.join(target, "repo-000", "docs", "service-spec.md"),
  `# Service spec\n\n| Field | Type |\n| --- | --- |\n| id | string |\n\n> Decision: keep the DTO flat.\n\n\`\`\`mermaid\ngraph TD; A-->B;\n\`\`\`\n`,
);

console.log(`fixture: ${target} (${repoCount} repos, ${files} files, big dir ${bigDirFiles})`);
