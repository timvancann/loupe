import { describe, expect, it } from 'vitest';
import { diffStat, headerNote, parseDiff } from './diff';

const MODIFIED = `diff --git a/models/a.sql b/models/a.sql
index 1111111..2222222 100644
--- a/models/a.sql
+++ b/models/a.sql
@@ -3,4 +3,5 @@ with source as (
     select
-        amount
+        amount,
+        method
     from source
\\ No newline at end of file
@@ -20 +21 @@
-x
+y
`;

describe('diff', () => {
	it('numbers both sides and drops the file headers', () => {
		const rows = parseDiff(MODIFIED);
		expect(rows.map((r) => [r.kind, r.old, r.new, r.text])).toEqual([
			['hunk', null, null, 'with source as ('],
			['ctx', 3, 3, '    select'],
			['del', 4, null, '        amount'],
			['add', null, 4, '        amount,'],
			['add', null, 5, '        method'],
			['ctx', 5, 6, '    from source'],
			['hunk', null, null, ''],
			['del', 20, null, 'x'],
			['add', null, 21, 'y']
		]);
		expect(diffStat(rows)).toEqual({ added: 3, removed: 2 });
	});

	it('a new file is all added; a deleted file all removed', () => {
		expect(parseDiff('@@ -0,0 +1,2 @@\n+a\n+b\n').map((r) => r.new)).toEqual([null, 1, 2]);
		const del = parseDiff('deleted file mode 100644\n--- a/x\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n');
		expect(diffStat(del)).toEqual({ added: 0, removed: 2 });
	});

	it('a diff without hunks says why', () => {
		const rename = 'diff --git a/a.sql b/b.sql\nsimilarity index 100%\nrename from a.sql\nrename to b.sql\n';
		expect(parseDiff(rename)).toEqual([]);
		expect(headerNote(rename)).toBe('Renamed without content changes.');
		expect(headerNote('diff --git a/x b/x\nold mode 100644\nnew mode 100755\n')).toBe('Only the file mode changed.');
		expect(headerNote('')).toBeNull();
	});
});
