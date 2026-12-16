import { diff } from "@codemirror/merge";
import type { ReviewFile, ReviewRequest } from "../types";
export type DiffMode = "unified" | "split";
export function repositoryName(path: string) { return path.split(/[\\/]\.wt[\\/]/)[0].split(/[\\/]/).filter(Boolean).slice(-1)[0] || path; }
export function feedbackTarget(request: ReviewRequest) {
  return request.source.prUrl
    ? `${request.source.prUrl.replace("https://github.com/", "").replace("/pull/", " #")} · ${request.source.head.slice(0,7)}`
    : `Local ${repositoryName(request.source.repo)} · ${request.source.baseRef} (${request.source.base.slice(0,7)}) → ${request.source.headRef} (${request.source.head.slice(0,7)})`;
}
export function fileName(path: string) { return path.split("/").slice(-1)[0] || path; }
export type Directory = { name:string; path:string; directories:Map<string,Directory>; files:ReviewFile[] };
export function tree(files:ReviewFile[]) {
  const root:Directory={name:"",path:"",directories:new Map(),files:[]};
  for(const file of files){
    let parent=root;
    for(const part of file.path.split("/").slice(0,-1)){
      if(!parent.directories.has(part))parent.directories.set(part,{name:part,path:parent.path?`${parent.path}/${part}`:part,directories:new Map(),files:[]});
      parent=parent.directories.get(part)!;
    }
    parent.files.push(file);
  }
  return root;
}
export function treeOrder(directory:Directory):ReviewFile[] {
  return [...directory.directories.values()].flatMap(treeOrder).concat(directory.files);
}

const statistics = new WeakMap<ReviewFile, { added: number; removed: number }>();
export function fileStats(file: ReviewFile) {
  const previous = statistics.get(file); if (previous) return previous;
  // Visual chunks can absorb unchanged lines. Diff whole lines instead, keeping
  // the terminator so a missing final newline is a change, not an extra row.
  const lines = (text:string) => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const before = lines(file.before), after = lines(file.after);
  const value = {added:after.length, removed:before.length};
  if (before.length && after.length) {
    // One Unicode scalar per distinct line; skip the UTF-16 surrogate range.
    const ids = new Map<string,string>();
    function token(line:string) {
      let id = ids.get(line);
      if (id === undefined) {
        id = String.fromCodePoint(ids.size < 0xd800 ? ids.size : ids.size + 0x800);
        ids.set(line,id);
      }
      return id;
    }
    const a = before.map(token).join(''), b = after.map(token).join('');
    value.added = value.removed = 0;
    for (const change of diff(a,b,{scanLimit:4096})) {
      value.removed += Array.from(a.slice(change.fromA,change.toA)).length;
      value.added += Array.from(b.slice(change.fromB,change.toB)).length;
    }
  }
  statistics.set(file,value); return value;
}
