/** Catégorie du filtre de l'accueil (miroir de `types::Category`). */
export interface Category {
  id: number;
  /** Nom brut du fournisseur (« [FR] RECEMENT AJOUTER »). */
  name: string;
  /** Nom nettoyé (« Recement Ajouter »). */
  display_name: string;
  /** Langue/région du préfixe (« FR », « EU », « MULTI »). */
  language?: string;
  /** Nombre de cartes visibles pour les types de média courants. */
  count: number;
}
