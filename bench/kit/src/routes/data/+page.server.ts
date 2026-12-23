import { rows } from '../../../../shared/rows';

const DATA_ROWS = 2000;

export const load = () => ({ rows: rows(DATA_ROWS) });
