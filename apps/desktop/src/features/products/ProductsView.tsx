import { ArrowUpRight, ChevronLeft, GraduationCap } from "@gravity-ui/icons";
import { Button, Card, Chip } from "@heroui/react";
import { useEffect, useId, useRef } from "react";
import { showHome } from "../../app/actions";
import { KOOMPI_SITE, PRODUCTS, type Product, type ProductGroup } from "../../data/koompiProducts";
import { useT } from "../../i18n";
import { ariaShortcut } from "../../hooks/useAppShortcuts";
import { openProductPage, productHost } from "../../lib/productLinks";

/**
 * The KOOMPI products page: what KOOMPI makes, in the Home tab in place of
 * Home (See all in More from KOOMPI, View › KOOMPI Products in the macOS
 * menu bar, Settings › About). Built like Home: every word sits on a Home
 * surface, never on the bare lattice; one surface for the heading, one per
 * group (software, schools, computers). Each product is one HeroUI Card that
 * is a single link-button to its page on koompi.com (or koompi.cloud),
 * opened in the browser; the card's foot names the site it opens.
 *
 * Built in and offline: no request, no remote images (data/koompiProducts.ts).
 * Back, Home (⌘1) and ⌘[ return to Home.
 */
export function ProductsView() {
  const t = useT();
  const titleRef = useRef<HTMLHeadingElement>(null);

  // Arriving, the page's title takes focus (the See all button that was
  // pressed is gone); leaving, focus goes back to See all if nothing else
  // claimed it (⌘L puts it in the address field).
  useEffect(() => {
    titleRef.current?.focus({ preventScroll: true });
    return () => {
      // Home was hidden, so plateFit fits the strip again first: try over
      // a few frames until See all can take focus.
      let tries = 0;
      const restore = () => {
        if (document.activeElement && document.activeElement !== document.body) return;
        const seeAll = document.querySelector<HTMLElement>(".home-strip__all");
        seeAll?.focus();
        if (document.activeElement !== seeAll && ++tries < 10) requestAnimationFrame(restore);
      };
      requestAnimationFrame(restore);
    };
  }, []);

  return (
    <div className="h-full overflow-y-auto">
      <div className="products-page mx-auto flex w-full max-w-[1360px] flex-col gap-4">
        <header className="products-head home-surface glass kr-rise rounded-2xl">
          <Button
            size="sm"
            variant="ghost"
            aria-label={t.products.backLabel}
            aria-keyshortcuts={ariaShortcut("[")}
            onPress={showHome}
            className="products-back rounded-full"
          >
            <ChevronLeft className="size-4" />
            {t.products.back}
          </Button>
          <div className="flex flex-wrap items-end justify-between gap-x-8 gap-y-3">
            <div className="min-w-0">
              <h1 ref={titleRef} tabIndex={-1} className="products-title">
                {t.products.title}
              </h1>
              <p className="products-lead">{t.products.lead}</p>
            </div>
            <Button variant="secondary" onPress={() => void openProductPage(KOOMPI_SITE)} className="shrink-0 rounded-full">
              {t.products.visitSite}
              <ArrowUpRight className="size-4" />
            </Button>
          </div>
        </header>
        <ProductSection group="software" title={t.products.software} />
        <ProductSection group="schools" title={t.products.schools} />
        <ProductSection group="computers" title={t.products.computers} note={t.products.pricesNote} />
      </div>
    </div>
  );
}

function ProductSection({ group, title, note }: { group: ProductGroup; title: string; note?: string }) {
  const titleId = useId();
  const products = PRODUCTS.filter((product) => product.group === group);
  return (
    <section aria-labelledby={titleId} className="products-section home-surface glass kr-rise rounded-2xl">
      <h2 id={titleId} className="home-title">
        {title}
      </h2>
      <ul className="products-grid" data-group={group}>
        {products.map((product) => (
          <li key={product.id} className="flex min-w-0">
            <ProductCard product={product} />
          </li>
        ))}
      </ul>
      {note && <p className="products-note">{note}</p>}
    </section>
  );
}

/**
 * One product. A transparent HeroUI Button over the whole card makes it a
 * single link-button (as in More from KOOMPI): its name is the product, its
 * price and the site it opens; the description and facts are read after it.
 */
function ProductCard({ product }: { product: Product }) {
  const t = useT();
  const descriptionId = useId();
  const factsId = useId();
  const text = t.products.items[product.id];
  const host = productHost(product.url);
  const price =
    product.fromUsd === undefined
      ? null
      : product.group === "schools"
        ? t.products.perMinistation(product.fromUsd)
        : t.products.from(product.fromUsd);
  const hasFacts = text.facts.length > 0;

  return (
    <Card className="product-card">
      <div className="product-card__head">
        <ProductTile product={product} />
        <div className="min-w-0 flex-1">
          <Card.Title lang="en" className="product-card__name">
            {product.name}
          </Card.Title>
          {price && <span className="product-card__price tabular">{price}</span>}
        </div>
      </div>
      <Card.Description id={descriptionId} className="product-card__description">
        {text.description}
      </Card.Description>
      {hasFacts && (
        <ul id={factsId} className="product-card__facts">
          {text.facts.map((fact) => (
            <li key={fact}>
              <Chip size="sm" className="product-card__fact">
                {fact}
              </Chip>
            </li>
          ))}
        </ul>
      )}
      <Card.Footer aria-hidden="true" className="product-card__foot">
        {product.group === "schools" ? t.products.estimate : host}
        <ArrowUpRight className="size-3.5" />
      </Card.Footer>
      <Button
        variant="ghost"
        aria-label={t.products.cardLabel(product.name, price, host)}
        aria-describedby={hasFacts ? `${descriptionId} ${factsId}` : descriptionId}
        onPress={() => void openProductPage(product.url)}
        className="product-card__hit"
      />
    </Card>
  );
}

/**
 * Software: the KOOMPI star on the product's accent (.product-tile, as in
 * More from KOOMPI). OneLab: an outline icon on a neutral tile, since only
 * software has a product colour. Computers: no tile; the price leads.
 */
function ProductTile({ product }: { product: Product }) {
  if (product.tile) {
    return (
      <span
        aria-hidden="true"
        className="product-tile product-card__tile"
        style={{ backgroundColor: product.tile.accent, color: product.tile.star }}
      />
    );
  }
  if (product.group === "schools") {
    return (
      <span aria-hidden="true" className="product-card__tile product-card__tile--neutral">
        <GraduationCap className="size-5" />
      </span>
    );
  }
  return null;
}
