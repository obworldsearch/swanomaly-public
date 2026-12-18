import { ListSkeleton } from "@/components/Skeletons";

export default function Loading() {
  return <ListSkeleton label="Loading the tables" rows={12} cols={7} />;
}
