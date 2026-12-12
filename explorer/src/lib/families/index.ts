import type { FamilyKey } from '../catalog';
import { anx } from './anx';
import { bcs } from './bcs';
import { bndcp } from './bndcp';
import { bndwr } from './bndwr';
import { capfl } from './capfl';
import { cdswp } from './cdswp';
import { cec } from './cec';
import { ceg } from './ceg';
import { clm } from './clm';
import { clnte } from './clnte';
import { com } from './com';
import { csh } from './csh';
import { ecn, safe } from './equity';
import { futur } from './futur';
import { fxout } from './fxout';
import { lax } from './lax';
import { mar } from './mar';
import { nam } from './nam';
import { nax } from './nax';
import { optns } from './optns';
import { pbn } from './pbn';
import { rep } from './rep';
import { stk } from './stk';
import { swaps } from './swaps';
import { swppv } from './swppv';
import { trswp } from './trswp';
import type { FamTerms, Family, Narr } from './types';
import { ump } from './ump';

export const FAM: Record<FamilyKey, (t: FamTerms, c: Narr) => Family> = {
  NAM: nam,
  ANX: anx,
  NAX: nax,
  LAX: lax,
  CLM: clm,
  UMP: ump,
  CSH: csh,
  PBN: pbn,
  STK: stk,
  COM: com,
  BNDCP: bndcp,
  BNDWR: bndwr,
  SWAPS: swaps,
  SWPPV: swppv,
  FXOUT: fxout,
  OPTNS: optns,
  FUTUR: futur,
  CAPFL: capfl,
  BCS: bcs,
  TRSWP: trswp,
  CEG: ceg,
  CDSWP: cdswp,
  CLNTE: clnte,
  CEC: cec,
  MAR: mar,
  REP: rep,
  SAFE: safe,
  ECN: ecn,
};

export * from './types';
