// Garde-fous du module WASM, testés sur le module construit (pas en natif) :
// la pile du moteur JavaScript est plus petite que celle d'un binaire natif.
//
//   ALGO_PKG=pkg-node node --test tests/limites.test.mjs   (depuis playground/)
//
// ALGO_PKG désigne un dossier produit par wasm-pack (`--target nodejs` ou
// `--target web`) ; par défaut `pkg/`.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const dir = resolve(import.meta.dirname, '..', process.env.ALGO_PKG ?? 'pkg');
const algo = await import(pathToFileURL(join(dir, 'algo_playground.js')).href);
// Cible web : initialisation explicite ; cible nodejs : déjà initialisé.
algo.initSync?.({module: readFileSync(join(dir, 'algo_playground_bg.wasm'))});

function run(source) {
  return JSON.parse(algo.run_algo(source, '[]', 1));
}

const RECURSIONS_SANS_FIN = {
  fonction: `fonction f(n : in entier) renvoie entier
debut
    renvoie f (n + 1);
fin
afficher (f (1));`,
  'fonction très imbriquée': `fonction f(n : in entier) renvoie entier
debut
    declarer i : entier;
    declarer s : entier;
    s <- 0;
    pour (i variant_de 1 a 2) faire
        si (i vaut 2)
            s <- ((((f (n + 1) + 1) - 1) * 1) + 0) + s;
        fsi
    ffaire
    renvoie s;
fin
afficher (f (1));`,
  procedure: `procedure p()
debut
    p ();
fin
p ();`,
};

for (const [forme, source] of Object.entries(RECURSIONS_SANS_FIN)) {
  test(`récursion sans fin (${forme}) : erreur E301, pas de plantage`, () => {
    const result = run(source);
    assert.equal(result.ok, false);
    assert.equal(result.code, 'E301');
    assert.match(result.message, /récursion trop profonde/);
  });
}

test('le module reste utilisable après une récursion sans fin', () => {
  run(RECURSIONS_SANS_FIN.fonction);
  assert.deepEqual(run('afficher (1);'), {ok: true, output: '1\n'});
});

test('une récursion légitime de 300 niveaux aboutit', () => {
  const source = `fonction f(n : in entier) renvoie entier
debut
    si (n vaut 0)
        renvoie 0;
    fsi
    renvoie 1 + f (n - 1);
fin
afficher (f (300));`;
  assert.deepEqual(run(source), {ok: true, output: '300\n'});
});
