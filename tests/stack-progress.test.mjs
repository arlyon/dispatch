import test from 'node:test';
import assert from 'node:assert/strict';
import {stackProgress} from '../src/stackProgress.ts';

const members=['a','b','c'].map((name,i)=>({reviewId:name,source:{base:i*2,head:i*2+2,headRef:name},commits:[{head:i*2+1},{head:i*2+2}]}));
const queue=members.map(m=>({id:m.reviewId,source:m.source,complete:false}));
const plan=(base,head,drafts={},reviews=queue)=>stackProgress({members},queue[0].source,'a',{base,head},reviews,drafts);

test('a commit save advances without completing the request or modifying drafts',()=>{
  const drafts={a:{comments:[{body:'Keep me'}]}};
  const result=plan(0,1,drafts);
  assert.deepEqual(result.writable.map(t=>[t.review.id,t.reviewed,t.finish]),[['a',[1],false]]);
  assert.equal(result.nextRange.head,2);
  assert.deepEqual(drafts.a,{comments:[{body:'Keep me'}]});
});

test('only completed original requests submit and a partial publication retry skips them',()=>{
  const drafts={a:{reviewedCommits:[1]},b:{reviewedCommits:[3]}};
  const first=plan(1,5,drafts);
  assert.deepEqual(first.writable.map(t=>[t.review.id,t.finish]),[['a',true],['b',true],['c',false]]);
  const retry=plan(1,5,drafts,[{...queue[0],complete:true},...queue.slice(1)]);
  assert.deepEqual(retry.writable.map(t=>t.review.id),['b','c']);
  assert.equal(retry.nextRange.head,6);
});

test('unlinked or discontinuous ranges never produce an inferred owner',()=>{
  assert.equal(plan(0,6,{},queue.slice(0,2)).unowned,true);
  assert.equal(plan(3,2),undefined);
  const broken=[members[0],{...members[1],source:{...members[1].source,base:99}}];
  assert.equal(stackProgress({members:broken},queue[0].source,'a',{base:0,head:4},queue,{}),undefined);
});

test('a single request covering the entire stack is not completed by its first PR',()=>{
  const original={id:'all',source:{base:0,head:6},complete:false};
  const result=stackProgress({members},original.source,original.id,{base:0,head:2},[original],{});
  assert.equal(result.writable.length,1);
  assert.equal(result.writable[0].finish,false);
  assert.equal(result.nextRange.head,3);
});
