import assert from 'node:assert/strict';
import test from 'node:test';
import { fileStats, tree, treeOrder } from '../src/components/review-ui.ts';

test('directory jumps and diff panels follow the nested sidebar order without changing the snapshot',()=>{
  const paths=['README','src/main','docs/index','src/lib/b','src/lib/a'];
  const files=paths.map(path=>({path}));
  const root=tree(files);
  assert.deepEqual(treeOrder(root).map(f=>f.path),['src/lib/b','src/lib/a','src/main','docs/index','README']);
  assert.equal(treeOrder(root.directories.get('src'))[0],files[3]);
  assert.deepEqual(files.map(f=>f.path),paths);
});

test('count changed lines, not display chunks or trailing empty editor rows',()=>{
  for(const [before,after,added,removed] of [
    ['a\n\nb\n','c\n\nd\n',2,2],
    ['','a\n\n',2,0],['a\n','',0,1],['','',0,0],
    ['a','a\n',1,1],['a\nb\n','a\nx\nb\n',1,0],
    ['same\nsame\nsame\n','same\n',0,2],
  ]) assert.deepEqual(fileStats({before,after}),{added,removed});
});
