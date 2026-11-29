import { expect, test } from 'bun:test';
import { agreement, KNOWN_FEATURES } from './run.mjs';

const inventory = () => ({
  mounted: 40, layers: 31, bounds: 3_000_000,
  features: Object.fromEntries(Object.entries(KNOWN_FEATURES).map(([name, count]) => [name, [count, count * 1000]])),
  private: { backdrop: [1, 1000], portal: [0, 0] },
});

test('the two inventories agree when their counts are equal and the features are the screen\'s', () => {
  expect(agreement(inventory(), inventory())).toEqual([]);
});

test('every difference is named, between the inventories and from the screen', () => {
  const recorded = inventory(), stopped = inventory();
  stopped.mounted = 41;
  stopped.features.group = [1, 999];
  recorded.features.corner = [2, 2000];
  stopped.features.corner = [2, 2000];
  expect(agreement(recorded, stopped)).toEqual([
    'mounted: the recorder counts 40, the stopped recording 41',
    'features.group: the recorder counts [1,1000], the stopped recording [1,999]',
    'features.corner: the screen has 1, the recorder counts 2',
  ]);
});

test('a runtime whose backdrop layer the recorder cannot name fails', () => {
  const recorded = inventory(), stopped = inventory();
  recorded.private.backdrop = 'unavailable';
  stopped.private.backdrop = 'unavailable';
  expect(agreement(recorded, stopped)).toEqual([
    'private.backdrop: the recorder finds "unavailable" under 1 material; this runtime\'s backdrop layer is not CABackdropLayer',
  ]);
  recorded.private.backdrop = [0, 0];
  stopped.private.backdrop = [0, 0];
  expect(agreement(recorded, stopped)).toHaveLength(1);
});
