import { ListSkeleton } from "@/components/Skeletons";

export default function Loading() {
  return <ListSkeleton label="Loading the blocks" rows={12} cols={8} />;
}
