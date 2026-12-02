# Exemples du cours

Programmes extraits des blocs ```` ```algo ```` du cours
[Wiki-BetterAlgoPapier](https://github.com/BetterIUTInfoAix/Wiki-BetterAlgoPapier),
commit `c361988ac0adde28b090324b6eeb892366de1a04`, dossier `docs/`.
Nom de fichier : `<chemin de la page>__<n° du bloc>.algo`.

- `valides/` : programmes que le compilateur doit accepter (`tests/cours.rs`).
- `invalides/` : erreurs volontaires de la page « erreurs fréquentes », qui
  doivent être refusées.

Les blocs qui ne sont pas des programmes (fragments d'expressions de la page
« opérateurs », comme `age vaut 18`) ne sont pas copiés.

Pour mettre à jour : extraire à nouveau les blocs `algo` des pages du cours,
trier chaque nouveau bloc dans `valides/` ou `invalides/`, mettre à jour le
commit ci-dessus, puis lancer `cargo test --test cours`.
