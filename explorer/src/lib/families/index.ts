import type { FamilyKey } from '../catalog';
import { ceg } from './ceg';
import { fxout } from './fxout';
import { optns } from './optns';
import { stk } from './stk';
import { swaps } from './swaps';
import type { FamTerms, Family, Narr } from './types';
import { ump } from './ump';

export const FAM: Record<FamilyKey, (t: FamTerms, c: Narr) => Family> = {
  UMP: ump,
  STK: stk,
  SWAPS: swaps,
  FXOUT: fxout,
  OPTNS: optns,
  CEG: ceg,
};

export * from './types';
