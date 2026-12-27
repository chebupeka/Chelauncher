import { type FormEvent, useState, useEffect, useRef } from "react";
import {
  launcherApi,
  readError,
  type ContentCategory,
  type ContentProject,
  type ContentKind,
  type Instance,
  type LoaderType,
} from "./api";
import { isAsset, type AssetTarget } from "./catalogLabels";
import { RequestCache } from "./requestCache";
/** The sites sort only mods and modpacks by genre, each kind with its own set. */
const kindGenres: Partial<Record<ContentKind, ContentCategory[]>> = {
  MODPACK: [
    "TECH",
    "MAGIC",
    "ADVENTURE",
    "EXPLORATION",
    "SCI_FI",
    "QUESTS",
    "SKYBLOCK",
    "HARDCORE",
    "EXPERT",
    "HORROR",
    "COMBAT",
    "MULTIPLAYER",
    "VANILLA_PLUS",
    "LIGHTWEIGHT",
    "KITCHEN_SINK",
    "MINI_GAME",
  ],
  MOD: [
    "TECH",
    "MAGIC",
    "ADVENTURE",
    "WORLD_GEN",
    "MOBS",
    "EQUIPMENT",
    "STORAGE",
    "FOOD",
    "UTILITY",
    "OPTIMIZATION",
    "DECORATION",
    "MAPS",
    "TRANSPORT",
    "REDSTONE",
    "CREATE",
    "HORROR",
    "LIBRARY",
  ],
};

const searchCache = new RequestCache<Awaited<ReturnType<typeof launcherApi.searchContent>>>(24, 60_000);

export function useCatalogSearch(
  kind: ContentKind,
  local: boolean,
  initialQuery: string | null | undefined,
  target?: Instance,
  assetTarget?: AssetTarget,
) {
  const [text, setText] = useState(initialQuery ?? "");
  const [query, setQuery] = useState(initialQuery ?? "");
  const lastRefresh = useRef(0);
  const [version, setVersion] = useState("");
  const [loader, setLoader] = useState<LoaderType | "">("");
  const [genre, setGenre] = useState<ContentCategory | "">("");
  const [page, setPage] = useState(0);
  const [refresh, setRefresh] = useState(0);
  const [results, setResults] = useState<ContentProject[]>([]);
  const [total, setTotal] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const filterVersion =
    kind === "MOD" ? (target?.minecraftVersion ?? "") : isAsset(kind) ? (assetTarget?.minecraftVersion ?? "") : version;
  // For Quilt both sites also return Fabric mods.
  const filterLoader = kind === "MOD" ? (target?.loader.loaderType ?? "") : kind === "MODPACK" ? loader : "";
  const genres = kindGenres[kind] ?? [];
  useEffect(() => {
    if (local) return;
    let active = true;
    setBusy(true);
    setError("");
    setResults([]);
    const args = [kind, query, page, filterVersion || null, filterLoader || null, genre || null] as const;
    const request = searchCache.get(
      JSON.stringify(args),
      () => launcherApi.searchContent(...args),
      refresh !== lastRefresh.current,
    );
    lastRefresh.current = refresh;
    request
      .then((result) => {
        if (active) {
          setResults(result.items);
          setTotal(result.totalCount);
        }
      })
      .catch((reason) => {
        if (active) {
          setError(readError(reason));
          setTotal(0);
        }
      })
      .finally(() => {
        if (active) setBusy(false);
      });
    return () => {
      active = false;
    };
  }, [local, kind, query, filterVersion, filterLoader, genre, page, refresh]);

  useEffect(() => {
    if (local || text.trim() === query) return;
    const timer = window.setTimeout(() => {
      setQuery(text.trim());
      setPage(0);
    }, 220);
    return () => window.clearTimeout(timer);
  }, [local, text, query]);

  function search(event?: FormEvent) {
    event?.preventDefault();
    setPage(0);
    setQuery(text.trim());
    setRefresh((value) => value + 1);
  }
  const pages = Math.max(1, Math.ceil(Math.min(total, 10000) / 20));
  function chooseGenre(next: ContentCategory | "") {
    setGenre(next);
    setPage(0);
  }
  return {
    text,
    setText,
    query,
    setQuery,
    version,
    setVersion,
    loader,
    setLoader,
    genre,
    setGenre,
    genres,
    chooseGenre,
    page,
    setPage,
    pages,
    setRefresh,
    results,
    total,
    busy,
    error,
    search,
  };
}
