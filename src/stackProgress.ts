import type { ReviewDraft, ReviewStack, ReviewSummary, Source, StackRange } from './types';

export function stackSteps(stack:ReviewStack){
  return stack.members.flatMap(member=>member.commits.map((commit,index)=>({
    ...commit,member,base:index===0?member.source.base:member.commits[index-1].head,
  })));
}

// Only immutable requests present in this stack can be completion targets. If
// a caller requested a combined range, that request owns its whole interval.
export function stackProgress(stack:ReviewStack, original:Source, id:string, shown:Source,
  queue:ReviewSummary[], drafts:Record<string,ReviewDraft>){
  const steps=stackSteps(stack);
  function interval(s:Source){
    const start=steps.findIndex(c=>c.base===s.base),end=steps.findIndex(c=>c.head===s.head);
    if(start<0||end<start)return [];
    const span=steps.slice(start,end+1);
    return span.every((c,i)=>!i||c.base===span[i-1].head)?span:[];
  }
  const selected=interval(shown);
  if(!selected.length)return;
  const current=interval(original);
  const owner=(step:typeof steps[number])=>current.includes(step)?id:step.member.reviewId;
  const byId=new Map(queue.map(r=>[r.id,r]));
  const done=new Set<string>();
  for(const step of steps){
    const target=owner(step);
    const review=target&&byId.get(target);
    if(target&&review&&!review.skipped&&(review.complete||drafts[target]?.reviewedCommits?.includes(step.head)))done.add(step.head);
  }
  const affected=new Set(selected.map(owner));
  const targets=[];
  for(const target of affected){
    const review=target&&byId.get(target);
    if(!review)continue;
    const commits=interval(review.source);
    const included=commits.filter(c=>selected.includes(c));
    if(!included.length)continue;
    const reviewed=commits.filter(c=>done.has(c.head)||selected.includes(c)).map(c=>c.head);
    targets.push({review,reviewed,finish:reviewed.length===commits.length});
  }
  const writable=targets.filter(t=>!t.review.complete);
  const after=steps.indexOf(selected[selected.length-1])+1;
  const next=[...steps.slice(after),...steps.slice(0,after)].find(step=>{const id=owner(step);return id&&byId.has(id)&&!byId.get(id)?.complete&&!selected.includes(step)&&!done.has(step.head);});
  const nextRange:StackRange|undefined=next&&{branch:next.member.source.headRef,base:next.base,head:next.head};
  return {targets,writable,done,nextRange,selected,unowned:affected.has(null)||targets.length!==affected.size};
}
