'use client';
import {useEffect,useRef,useState} from 'react';
export default function AnimatedNumber({value,format,animate=true,reset=0}:{value:number|null|undefined,format?:(n:number)=>string,animate?:boolean,reset?:number}){
 const n=typeof value==='number'&&Number.isFinite(value)?value:null;
 const prev=useRef<number|null>(null);const lastReset=useRef(reset);
 const [motion,setMotion]=useState<{kind:string;seq:number}>({kind:'',seq:0});
 useEffect(()=>{
  const old=prev.current;prev.current=n;
  const baseline=lastReset.current!==reset;lastReset.current=reset;
  if(!animate||baseline||n===null||old===null||n===old){setMotion(m=>m.kind?{...m,kind:''}:m);return;}
  setMotion(m=>({kind:n>old?'bounce-up':'bounce-down',seq:m.seq+1}));
  const t=setTimeout(()=>setMotion(m=>({...m,kind:''})),450);return()=>clearTimeout(t);
 },[n,animate,reset]);
 return <span className="num"><span key={motion.seq} className={animate?motion.kind:''}>{n===null?'—':format?format(n):String(n)}</span></span>;
}
