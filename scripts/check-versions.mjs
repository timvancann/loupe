// Fails when the npm, Cargo and Tauri manifests disagree on the version, or when
// a release tag passed as the first argument (for example v0.1.0) does not match them.
import { readFileSync } from 'node:fs';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const versions = {
	'package.json': JSON.parse(read('package.json')).version,
	'package-lock.json': JSON.parse(read('package-lock.json')).packages[''].version,
	'src-tauri/tauri.conf.json': JSON.parse(read('src-tauri/tauri.conf.json')).version,
	'src-tauri/Cargo.toml': read('src-tauri/Cargo.toml').match(/^version = "(.+)"/m)[1]
};
const tag = process.argv[2];
if (tag) versions.tag = tag.replace(/^v/, '');

if (new Set(Object.values(versions)).size > 1) {
	console.error('Versions differ:', versions);
	process.exit(1);
}
