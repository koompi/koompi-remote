import { ArrowUpRight, ChevronLeft, Display, GraduationCap } from "@gravity-ui/icons";
import { Button, Card, Chip } from "@heroui/react";
import { useEffect, useId, useMemo, useRef } from "react";
import { showHome } from "../../app/actions";
import { useLanguage, useT } from "../../i18n";
import { ariaShortcut } from "../../hooks/useAppShortcuts";
import {
  KOOMPI_SITE,
  PRODUCT_GROUPS,
  refreshKoompiProducts,
  shownProducts,
  useKoompiProducts,
  type ProductGroup,
  type ShownProduct,
} from "../../lib/koompiProducts";
import { openProductPage, productHost } from "../../lib/productLinks";
import { useProductPhoto } from "../../lib/productPhotos";
import { useHomeReady } from "../home/notices";

/**
 * The KOOMPI products page: what KOOMPI makes, in the Home tab in place of
 * Home (See all in More from KOOMPI, View › KOOMPI Products in the macOS
 * menu bar, Settings › About). Built like Home: every word sits on a Home
 * surface, never on the bare lattice; one surface for the heading, one per
 * group (software, schools, computers). Each product is one HeroUI Card that
 * is a single link-button to its page on koompi.com (or koompi.cloud),
 * opened in the browser; the card's foot names the site it opens. Cards are
 * built like More from KOOMPI's (user, 2026-12-18): a 16:9 picture on top,
 * then the name with an arrow out.
 *
 * The products come from the products list (lib/koompiProducts.ts): the
 * built-in copy, or the last one downloaded from KOOMPI's admin, in the
 * current language. A group with no products has no section. A product's
 * picture comes from KOOMPI's admin (lib/productPhotos.ts). Opening the page
 * checks for a fresh list at most once a day, and only once Home is ready,
 * so setup sends no request.
 * Back, Home (⌘1) and ⌘[ return to Home.
 */
export function ProductsView() {
  const t = useT();
  const language = useLanguage();
  const all = useKoompiProducts();
  const ready = useHomeReady();
  const titleRef = useRef<HTMLHeadingElement>(null);
  const products = useMemo(() => shownProducts(all, language), [all, language]);
  const groups = PRODUCT_GROUPS.map((group) => ({
    group,
    products: products.filter((product) => product.group === group),
  })).filter((section) => section.products.length > 0);
  const priced = products.some((product) => product.fromUsd !== undefined);

  useEffect(() => {
    if (ready) refreshKoompiProducts();
  }, [ready]);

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
            <Button
              variant="secondary"
              onPress={() => void openProductPage(KOOMPI_SITE)}
              className="opens-browser shrink-0 rounded-full"
            >
              {t.products.visitSite}
              <ArrowUpRight className="size-4" />
            </Button>
          </div>
        </header>
        {/* The prices note goes under the last section (Computers, when there are any). */}
        {groups.map((section, index) => (
          <ProductSection
            key={section.group}
            group={section.group}
            title={t.products[section.group]}
            products={section.products}
            note={priced && index === groups.length - 1 ? t.products.pricesNote : undefined}
          />
        ))}
      </div>
    </div>
  );
}

interface ProductSectionProps {
  group: ProductGroup;
  title: string;
  products: ShownProduct[];
  note?: string;
}

function ProductSection({ group, title, products, note }: ProductSectionProps) {
  const titleId = useId();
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
 * The picture and the arrow are decorative.
 */
function ProductCard({ product }: { product: ShownProduct }) {
  const t = useT();
  const descriptionId = useId();
  const factsId = useId();
  const host = productHost(product.url);
  const price =
    product.fromUsd === undefined
      ? null
      : product.group === "schools"
        ? t.products.perMinistation(product.fromUsd)
        : t.products.from(product.fromUsd);
  const hasFacts = product.facts.length > 0;

  return (
    <Card className="product-card">
      <ProductArt product={product} />
      <div className="product-card__body">
        <div className="product-card__head">
          <Card.Title lang="en" className="product-card__name">
            {product.name}
          </Card.Title>
          <ArrowUpRight aria-hidden="true" className="product-card__out size-4 shrink-0" />
        </div>
        {price && <span className="product-card__price tabular">{price}</span>}
        <Card.Description id={descriptionId} lang={product.textLang} className="product-card__description">
          {product.description}
        </Card.Description>
        {hasFacts && (
          <ul id={factsId} lang={product.textLang} className="product-card__facts">
            {product.facts.map((fact, index) => (
              <li key={`${index}:${fact}`}>
                <Chip size="sm" className="product-card__fact">
                  {fact}
                </Chip>
              </li>
            ))}
          </ul>
        )}
        <Card.Footer aria-hidden="true" className="product-card__foot">
          {product.group === "schools" ? t.products.estimate : host}
        </Card.Footer>
      </div>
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
 * The card's 16:9 picture, decorative: its picture from KOOMPI's admin;
 * else KOOMPI Remote's own art for it (Lab, Cloud, OS: while the picture
 * loads, if it can't, or when the list can't say); else, in the middle of
 * the same space as on Home, software's KOOMPI star on its accent
 * (.product-tile), or an outline icon on a neutral tile (only software has
 * a product colour; a tile in the list for any other group is ignored).
 * While a picture loads with no art to stand in, the space stays empty, so
 * nothing moves.
 */
function ProductArt({ product }: { product: ShownProduct }) {
  const photo = useProductPhoto(product.photo?.path);
  const picture = photo ?? product.art;
  let mark = null;
  if (picture) {
    mark = <img src={picture} alt="" width={960} height={540} decoding="async" draggable={false} />;
  } else if (photo === null) {
    if (product.group === "software" && product.tile) {
      mark = (
        <span
          className="product-tile product-card__mark"
          style={{ backgroundColor: product.tile.accent, color: product.tile.star }}
        />
      );
    } else {
      const Icon = product.group === "schools" ? GraduationCap : Display;
      mark = (
        <span className="product-card__mark product-card__mark--neutral">
          <Icon className="size-8" />
        </span>
      );
    }
  }
  return (
    <div aria-hidden="true" className="product-card__art">
      {mark}
    </div>
  );
}
